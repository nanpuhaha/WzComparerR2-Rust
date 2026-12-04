#!/usr/bin/env python3
"""Run deterministic Layer 5 smoke checks for wzd CLI and verify-skill link integrity."""

import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]
SAMPLE = ROOT / "samples" / "Sample.wz"
CLI_TIMEOUT_SECS = 60


def expect(condition, message):
    if not condition:
        raise RuntimeError(message)


def check_doc_links():
    doc_files = [
        ROOT / "AGENTS.md",
        ROOT / "CODING_STANDARDS.md",
        ROOT / ".github" / "pull_request_template.md",
        *sorted((ROOT / ".agents" / "skills" / "verify").rglob("*.md")),
    ]
    checked = 0
    broken = []
    for doc in doc_files:
        text = doc.read_text(encoding="utf-8")
        for match in re.finditer(r"\[[^\]]+\]\(([^)]+)\)", text):
            target = match.group(1)
            if target.startswith(("http://", "https://", "#")):
                continue
            checked += 1
            path_part = target.partition("#")[0]
            if not (doc.parent / path_part).resolve().exists():
                broken.append(f"{doc.relative_to(ROOT)} -> {target}")
    if broken:
        for item in broken:
            print(f"broken doc link: {item}", file=sys.stderr)
        return 1
    print(f"PASS doc links ({checked} checked, 0 broken)")
    return 0


def build_wzd():
    subprocess.run(
        ["cargo", "build", "--locked", "-p", "wz-cli", "--bin", "wzd"],
        cwd=ROOT,
        check=True,
    )
    suffix = ".exe" if sys.platform == "win32" else ""
    binary = ROOT / "target" / "debug" / f"wzd{suffix}"
    expect(binary.exists(), f"wzd binary missing after build: {binary}")
    return binary


def run_cmd(args):
    try:
        result = subprocess.run(
            args,
            cwd=ROOT,
            capture_output=True,
            text=True,
            encoding="utf-8",
            errors="replace",
            timeout=CLI_TIMEOUT_SECS,
        )
    except subprocess.TimeoutExpired as exc:
        raise RuntimeError(
            f"command timed out after {CLI_TIMEOUT_SECS}s: {' '.join(args)}"
        ) from exc
    if result.returncode != 0:
        raise RuntimeError(
            f"command failed ({result.returncode}): {' '.join(args)}\n"
            f"{result.stdout}{result.stderr}"
        )
    return result.stdout


def check_cli_smoke(wzd):
    info = json.loads(run_cmd([str(wzd), "info", str(SAMPLE), "--json"]))
    expect(info["image_count"] == 2, f"unexpected image_count: {info}")
    expect(info["node_count"] == 4, f"unexpected node_count: {info}")
    expect(info["version"] == 776, f"unexpected version: {info}")
    expect(info["files"][0]["header"] == "PKG1 (v47)", f"unexpected header: {info}")
    print("PASS wzd info --json")

    tree = json.loads(run_cmd([str(wzd), "tree", str(SAMPLE), "--json"]))
    root_children = {child["name"]: child for child in tree[0]["children"]}
    expect("Flat.img" in root_children, f"missing Flat.img: {tree}")
    item_children = {child["name"] for child in root_children["Item"]["children"]}
    expect("100.img" in item_children, f"missing Item/100.img: {tree}")
    print("PASS wzd tree --json")

    diff = json.loads(
        run_cmd([str(wzd), "diff", str(SAMPLE), str(SAMPLE), "--format", "json"])
    )
    expect(diff["summary"]["total_changes"] == 0, f"unexpected self-diff: {diff}")
    expect(diff["entries"] == [], f"unexpected diff entries: {diff}")
    print("PASS wzd diff --format json")

    with tempfile.TemporaryDirectory(prefix="wz-verify-smoke-") as tmp:
        tmp_path = Path(tmp)
        dump_dir = tmp_path / "dump"
        run_cmd(
            [str(wzd), "dump", str(SAMPLE), "-o", str(dump_dir), "--format", "json"]
        )
        dumped = {p.name: p for p in dump_dir.rglob("*.json")}
        expect(
            {"Flat.img.json", "100.img.json"}.issubset(dumped.keys()),
            f"missing dumped json files: {sorted(dumped.keys())}",
        )
        for name in ("Flat.img.json", "100.img.json"):
            payload = json.loads(dumped[name].read_text(encoding="utf-8"))
            expect(
                isinstance(payload, dict) and bool(payload),
                f"empty or malformed dumped JSON in {name}: {payload}",
            )
        print("PASS wzd dump --format json")

        audit_out = tmp_path / "audit.json"
        run_cmd(
            [
                str(wzd),
                "audit",
                str(SAMPLE),
                "--format",
                "json",
                "--verify-canvas",
                "--verify-sound",
                "--verify-links",
                "-o",
                str(audit_out),
            ]
        )
        audit = json.loads(audit_out.read_text(encoding="utf-8"))
        expect(audit["archives_failed"] == 0, f"audit archives_failed: {audit}")
        expect(audit["images_failed"] == 0, f"audit images_failed: {audit}")
        expect(audit["canvases_verified"] == 1, f"audit canvases_verified: {audit}")
        expect(audit["canvas_failures"] == 0, f"audit canvas_failures: {audit}")
        expect(audit["sounds_verified"] == 1, f"audit sounds_verified: {audit}")
        expect(audit["sound_failures"] == 0, f"audit sound_failures: {audit}")
        expect(audit["failures"] == [], f"audit failures: {audit}")
        print(
            "PASS wzd audit --format json --verify-canvas --verify-sound --verify-links"
        )


def main():
    if check_doc_links() != 0:
        return 1
    wzd = build_wzd()
    check_cli_smoke(wzd)
    return 0


if __name__ == "__main__":
    sys.exit(main())

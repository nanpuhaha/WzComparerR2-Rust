#!/usr/bin/env python3
"""Check dependency directions in the Rust workspace without building it."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]

# The application and binding crates are leaf entry points.
# GUI frameworks stay inside wz-gui; wgpu stays inside wz-map and wz-render.
ALLOWED_DEPENDENTS = {
    "wz-cli": set(),
    "wz-gui": set(),
    "wz-python": set(),
    "wz-wasm": set(),
    "wz-i18n": {"wz-gui"},
    "wz-model": {"wz-charasim", "wz-diff", "wz-gui", "wz-map", "wz-render"},
    "wz-diff": {"wz-cli", "wz-gui"},
    "wz-charasim": {"wz-cli", "wz-gui"},
    "wz-patcher": {"wz-cli", "wz-gui"},
    "wz-map": {"wz-cli", "wz-gui"},
    "wz-render": {"wz-cli", "wz-gui", "wz-map"},
    "wgpu": {"wz-map", "wz-render"},
    "eframe": {"wz-gui"},
    "rfd": {"wz-gui"},
}


def check_boundaries():
    result = subprocess.run(
        ["cargo", "metadata", "--no-deps", "--locked", "--format-version", "1"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
    )
    if result.returncode:
        return result.returncode

    metadata = json.loads(result.stdout)
    workspace_members = set(metadata["workspace_members"])
    violations = set()
    missing_lints = []
    for package in metadata["packages"]:
        if package["id"] not in workspace_members:
            continue
        manifest_data = tomllib.loads(
            Path(package["manifest_path"]).read_text(encoding="utf-8")
        )
        lints = manifest_data.get("lints")
        if not isinstance(lints, dict) or lints.get("workspace") is not True:
            missing_lints.append(package["name"])
        for dependency in package["dependencies"]:
            name = dependency["name"]
            allowed = ALLOWED_DEPENDENTS.get(name)
            if allowed is not None and package["name"] not in allowed:
                violations.add((package["name"], name))

    for dependent, dependency in sorted(violations):
        print(f"forbidden dependency: {dependent} -> {dependency}", file=sys.stderr)
    for crate in sorted(missing_lints):
        print(f"missing workspace lint inheritance: {crate}", file=sys.stderr)
    if violations or missing_lints:
        return 1

    print("Crate dependency boundaries passed.")
    return 0


def self_test():
    cases = (
        ("baseline", None, None, None),
        ("allowed", "wz-diff", "sha2.workspace = true", None),
        ("render", "wz-diff", "wz-render.workspace = true", "wz-render"),
        ("map", "wz-diff", "wz-map.workspace = true", "wz-map"),
        ("gpu", "wz-model", "wgpu.workspace = true", "wgpu"),
        ("eframe", "wz-diff", "eframe.workspace = true", "eframe"),
        ("rfd", "wz-diff", "rfd.workspace = true", "rfd"),
        ("i18n", "wz-diff", "wz-i18n.workspace = true", "wz-i18n"),
        ("model", "wz-patcher", "wz-model.workspace = true", "wz-model"),
        ("diff", "wz-model", "wz-diff.workspace = true", "wz-diff"),
        ("charasim", "wz-model", "wz-charasim.workspace = true", "wz-charasim"),
        ("patcher", "wz-model", "wz-patcher.workspace = true", "wz-patcher"),
        (
            "gui alias", "wz-diff",
            'desktop = { package = "wz-gui", path = "../wz-gui" }', "wz-gui",
        ),
        ("cli", "wz-diff", 'wz-cli = { path = "../wz-cli" }', "wz-cli"),
        ("python", "wz-diff", 'wz-python = { path = "../wz-python" }', "wz-python"),
        ("wasm", "wz-diff", 'wz-wasm = { path = "../wz-wasm" }', "wz-wasm"),
    )
    baseline_result = subprocess.run(
        [sys.executable, str(Path(__file__).resolve())],
        cwd=ROOT,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )
    if (
        baseline_result.returncode != 0
        or "Crate dependency boundaries passed." not in baseline_result.stdout
    ):
        print(
            f"FAIL baseline (exit {baseline_result.returncode})\n"
            f"{baseline_result.stdout}{baseline_result.stderr}",
            file=sys.stderr,
        )
        return 1
    print(f"PASS baseline (exit {baseline_result.returncode})")

    with tempfile.TemporaryDirectory(prefix="wz-boundaries-") as directory:
        scratch = Path(directory).resolve()
        checkout = scratch / "checkout"
        git = ["git", "-C", str(ROOT), "worktree"]
        subprocess.run([*git, "add", "--detach", str(checkout), "HEAD"], check=True)
        try:
            checker = checkout / "scripts" / Path(__file__).name
            checker.parent.mkdir(exist_ok=True)
            shutil.copyfile(__file__, checker)
            shutil.copyfile(ROOT / "Cargo.toml", checkout / "Cargo.toml")
            shutil.copyfile(ROOT / "Cargo.lock", checkout / "Cargo.lock")
            for manifest in (ROOT / "crates").glob("*/Cargo.toml"):
                rel = manifest.relative_to(ROOT)
                shutil.copyfile(manifest, checkout / rel)
            for label, package, declaration, forbidden in cases[1:]:
                if package:
                    manifest = checkout / "crates" / package / "Cargo.toml"
                    original = manifest.read_bytes()
                    newline = b"\r\n" if b"\r\n" in original else b"\n"
                    section = b"[dependencies]" + newline
                    if section not in original:
                        raise RuntimeError(f"Missing [dependencies] in {manifest}")
                    manifest.write_bytes(
                        original.replace(section, section + declaration.encode() + newline, 1)
                    )
                try:
                    result = subprocess.run(
                        [sys.executable, str(checker)], cwd=checkout,
                        capture_output=True, text=True, encoding="utf-8", errors="replace",
                    )
                finally:
                    if package:
                        manifest.write_bytes(original)
                diagnostic = f"forbidden dependency: {package} -> {forbidden}"
                if forbidden:
                    passed = result.returncode == 1 and diagnostic in result.stderr.splitlines()
                else:
                    passed = (
                        result.returncode == 0
                        and "Crate dependency boundaries passed." in result.stdout
                    )
                if not passed:
                    print(
                        f"FAIL {label} (exit {result.returncode})\n{result.stdout}{result.stderr}",
                        file=sys.stderr,
                    )
                    return 1
                print(f"PASS {label} (exit {result.returncode})")
                if forbidden:
                    print(f"  {diagnostic}")

            # Verify that replacing [lints] workspace = true with local overrides fails even
            # when unrelated `workspace = true` dependency lines exist in the same manifest.
            lint_manifest = checkout / "crates" / "wz-model" / "Cargo.toml"
            lint_original = lint_manifest.read_bytes()
            try:
                lint_text = lint_manifest.read_text(encoding="utf-8").replace(
                    "[lints]\nworkspace = true",
                    '[lints.rust]\nunsafe_code = "allow"',
                )
                lint_manifest.write_text(lint_text, encoding="utf-8")
                lint_result = subprocess.run(
                    [sys.executable, str(checker)], cwd=checkout,
                    capture_output=True, text=True, encoding="utf-8", errors="replace",
                )
            finally:
                lint_manifest.write_bytes(lint_original)
            lint_diag = "missing workspace lint inheritance: wz-model"
            if lint_result.returncode != 1 or lint_diag not in lint_result.stderr.splitlines():
                print(
                    f"FAIL lint override (exit {lint_result.returncode})\n"
                    f"{lint_result.stdout}{lint_result.stderr}",
                    file=sys.stderr,
                )
                return 1
            print(f"PASS lint override (exit {lint_result.returncode})")
            print(f"  {lint_diag}")
        finally:
            if checkout.resolve().parent != scratch:
                raise RuntimeError(f"Refusing to remove worktree outside {scratch}")
            subprocess.run([*git, "remove", "--force", str(checkout)], check=True)
    return 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--self-test", action="store_true", help="replay boundary cases in a disposable HEAD worktree"
    )
    args = parser.parse_args()
    sys.exit(self_test() if args.self_test else check_boundaries())

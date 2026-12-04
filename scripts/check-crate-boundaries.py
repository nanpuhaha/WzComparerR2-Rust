#!/usr/bin/env python3
"""Replay crate-boundary cases through `cargo deny check bans`, one scratch worktree per case."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]

# (label, crate manifest to edit, declaration line, expected banned crate or None)
CASES = (
    ("baseline", None, None, None),
    ("legit wz-diff+regex", "wz-diff", "regex.workspace = true", None),
    ("wz-core->wz-render", "wz-core", "wz-render.workspace = true", "wz-render"),
    ("wz-db->wgpu", "wz-db", "wgpu.workspace = true", "wgpu"),
    ("wz-diff->wz-avatar", "wz-diff", "wz-avatar.workspace = true", "wz-avatar"),
    ("wz-core->mlua", "wz-core", "mlua.workspace = true", "mlua"),
    ("wz-core->wz-lua", "wz-core", "wz-lua.workspace = true", "wz-lua"),
    (
        "wz-db->eframe",
        "wz-db",
        'eframe = { version = "0.37", default-features = false, features = ["wgpu"] }',
        "wgpu",
    ),
)


def add_dependency(manifest, declaration):
    original = manifest.read_bytes()
    newline = b"\r\n" if b"\r\n" in original else b"\n"
    section = b"[dependencies]" + newline
    if section not in original:
        raise RuntimeError(f"Missing [dependencies] in {manifest}")
    manifest.write_bytes(original.replace(section, section + declaration.encode() + newline, 1))
    return original


def run_case(checkout, crate, declaration, banned):
    manifest = checkout / "crates" / str(crate) / "Cargo.toml"
    original = add_dependency(manifest, declaration) if crate else None
    try:
        # CI sets CARGO_TERM_COLOR=always; ANSI codes would break the substring checks.
        result = subprocess.run(
            ["cargo", "deny", "--color", "never", "check", "bans"], cwd=checkout,
            capture_output=True, text=True, encoding="utf-8", errors="replace",
        )
    finally:
        if original is not None:
            manifest.write_bytes(original)
    output = result.stdout + result.stderr
    if banned:
        ok = result.returncode != 0 and f"error[banned]: crate '{banned} = " in output
        expect = f"nonzero exit with error[banned] for {banned}"
    else:
        ok = result.returncode == 0 and "bans ok" in output
        expect = "exit 0 with 'bans ok'"
    lines = output.strip().splitlines()
    summary = [line for line in lines if line.startswith("bans ")]
    tail = "\n".join(summary + lines[-5:])
    return ok, f"{expect}, actual exit {result.returncode}\n{tail}"


def run_in_worktree(scratch, index, case):
    label, crate, declaration, banned = case
    if crate is None:
        ok, detail = run_case(ROOT, None, None, banned)
        return label, ok, detail
    checkout = scratch / f"case-{index}"
    git = ["git", "-C", str(ROOT), "worktree"]
    subprocess.run([*git, "add", "--detach", str(checkout), "HEAD"], check=True, capture_output=True)
    try:
        shutil.copyfile(ROOT / "deny.toml", checkout / "deny.toml")
        ok, detail = run_case(checkout, crate, declaration, banned)
    finally:
        if checkout.resolve().parent != scratch:
            raise RuntimeError(f"Refusing to remove worktree outside {scratch}")
        subprocess.run([*git, "remove", "--force", str(checkout)], check=True, capture_output=True)
    return label, ok, detail


def main():
    if shutil.which("cargo-deny") is None:
        print("cargo-deny not found; install with `cargo install cargo-deny`", file=sys.stderr)
        return 2
    failed = False
    with tempfile.TemporaryDirectory(prefix="wz-boundaries-") as directory:
        scratch = Path(directory).resolve()
        with ThreadPoolExecutor(max_workers=len(CASES)) as pool:
            results = pool.map(lambda item: run_in_worktree(scratch, *item), enumerate(CASES))
            for label, ok, detail in results:
                print(f"PASS {label}" if ok else f"FAIL {label}: {detail}")
                failed |= not ok
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())

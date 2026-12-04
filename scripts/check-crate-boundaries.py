#!/usr/bin/env python3
"""Check dependency directions in the Rust workspace without building it."""

import argparse
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


ROOT = Path(__file__).resolve().parents[1]

# The application crates are entry points. Map and render own the GPU-facing code.
ALLOWED_DEPENDENTS = {
    "wz-cli": set(),
    "wz-gui": set(),
    "wz-map": {"wz-cli", "wz-gui"},
    "wz-render": {"wz-cli", "wz-gui", "wz-map"},
    "wgpu": {"wz-map", "wz-render"},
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
    for package in metadata["packages"]:
        if package["id"] not in workspace_members:
            continue
        for dependency in package["dependencies"]:
            name = dependency["name"]
            allowed = ALLOWED_DEPENDENTS.get(name)
            if allowed is not None and package["name"] not in allowed:
                violations.add((package["name"], name))

    for dependent, dependency in sorted(violations):
        print(f"forbidden dependency: {dependent} -> {dependency}", file=sys.stderr)
    if violations:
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
        (
            "gui alias", "wz-diff",
            'desktop = { package = "wz-gui", path = "../wz-gui" }', "wz-gui",
        ),
        ("cli", "wz-diff", 'wz-cli = { path = "../wz-cli" }', "wz-cli"),
    )
    with tempfile.TemporaryDirectory(prefix="wz-boundaries-") as directory:
        scratch = Path(directory).resolve()
        checkout = scratch / "checkout"
        git = ["git", "-C", str(ROOT), "worktree"]
        subprocess.run([*git, "add", "--detach", str(checkout), "HEAD"], check=True)
        try:
            checker = checkout / "scripts" / Path(__file__).name
            checker.parent.mkdir(exist_ok=True)
            shutil.copyfile(__file__, checker)
            for label, package, declaration, forbidden in cases:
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

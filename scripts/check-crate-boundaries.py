#!/usr/bin/env python3
"""Replay crate-boundary cases through `cargo deny check bans`, one scratch worktree per case."""

from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import shutil
import subprocess
import threading
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]

# A graph is (manifest, config) relative to the repo root. wz-gui lives outside the
# workspace (ADR-0003) with its own lockfile and its own deny.toml.
ROOT_GRAPH = ("Cargo.toml", "deny.toml")
GUI_GRAPH = ("crates/wz-gui/Cargo.toml", "crates/wz-gui/deny.toml")

# (label, graph, crate manifest to edit, declaration line, expected banned crate or None)
CASES = (
    ("baseline", ROOT_GRAPH, None, None, None),
    ("legit wz-diff+regex", ROOT_GRAPH, "wz-diff", "regex.workspace = true", None),
    ("wz-core->wz-render", ROOT_GRAPH, "wz-core", "wz-render.workspace = true", "wz-render"),
    ("wz-db->wgpu", ROOT_GRAPH, "wz-db", "wgpu.workspace = true", "wgpu"),
    ("wz-diff->wz-avatar", ROOT_GRAPH, "wz-diff", "wz-avatar.workspace = true", "wz-avatar"),
    ("wz-core->mlua", ROOT_GRAPH, "wz-core", "mlua.workspace = true", "mlua"),
    ("wz-core->wz-lua", ROOT_GRAPH, "wz-core", "wz-lua.workspace = true", "wz-lua"),
    (
        "wz-db->eframe",
        ROOT_GRAPH,
        "wz-db",
        'eframe = { version = "0.37", default-features = false, features = ["wgpu"] }',
        "wgpu",
    ),
    ("gui baseline", GUI_GRAPH, None, None, None),
    ("gui legit wz-gui+log", GUI_GRAPH, "wz-gui", 'log = "0.4"', None),
    ("gui wz-core->wz-render", GUI_GRAPH, "wz-core", "wz-render.workspace = true", "wz-render"),
    ("gui wz-core->wz-lua", GUI_GRAPH, "wz-core", "wz-lua.workspace = true", "wz-lua"),
    (
        "gui wz-db->eframe",
        GUI_GRAPH,
        "wz-db",
        'eframe = { version = "0.37", default-features = false, features = ["wgpu"] }',
        "eframe",
    ),
    ("gui wz-db->egui-wgpu", GUI_GRAPH, "wz-db", 'egui-wgpu = "0.37"', "egui-wgpu"),
)


def add_dependency(manifest, declaration):
    original = manifest.read_bytes()
    newline = b"\r\n" if b"\r\n" in original else b"\n"
    section = b"[dependencies]" + newline
    if section not in original:
        raise RuntimeError(f"Missing [dependencies] in {manifest}")
    manifest.write_bytes(original.replace(section, section + declaration.encode() + newline, 1))
    return original


def run_case(checkout, graph, crate, declaration, banned):
    manifest = checkout / "crates" / str(crate) / "Cargo.toml"
    original = add_dependency(manifest, declaration) if crate else None
    try:
        # CI sets CARGO_TERM_COLOR=always; ANSI codes would break the substring checks.
        result = subprocess.run(
            ["cargo", "deny", "--color", "never", "--manifest-path", graph[0],
             "--config", graph[1], "check", "bans"], cwd=checkout,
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


# `git worktree add/remove` 는 저장소의 공유 메타데이터(.git/worktrees, config)를 잠근다.
# 여러 스레드가 동시에 부르면 잠금 경합으로 실패하므로(exit 128) 그 둘만 차례로 돌린다.
WORKTREE_LOCK = threading.Lock()


def run_in_worktree(scratch, index, case):
    label, graph, crate, declaration, banned = case
    if crate is None:
        ok, detail = run_case(ROOT, graph, None, None, banned)
        return label, ok, detail
    checkout = scratch / f"case-{index}"
    git = ["git", "-C", str(ROOT), "worktree"]
    with WORKTREE_LOCK:
        subprocess.run([*git, "add", "--detach", str(checkout), "HEAD"], check=True, capture_output=True)
    try:
        for _, config in (ROOT_GRAPH, GUI_GRAPH):
            shutil.copyfile(ROOT / config, checkout / config)
        ok, detail = run_case(checkout, graph, crate, declaration, banned)
    finally:
        if checkout.resolve().parent != scratch:
            raise RuntimeError(f"Refusing to remove worktree outside {scratch}")
        with WORKTREE_LOCK:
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

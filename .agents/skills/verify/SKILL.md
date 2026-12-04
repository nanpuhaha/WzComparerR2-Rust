---
name: verify
description: Verify WzComparerR2-Rust desktop GUI and wz CLI behavior with real WZ data, preserved evidence, and Kagamia and seotbeo release comparisons when needed.
---

# Verify WzComparerR2-Rust

Run from the repository root. The native egui desktop app is the primary surface. The `wz` CLI also exposes archive inspection, comparison, export, and Lua. Read [the feature map](features/README.md) and select the affected entry points.

## Launch

Build only the surfaces needed for the feature. Require exit code zero for each build.

```powershell
cargo build --locked --release -p wz-cli --bin wz
cargo build --locked --manifest-path crates/wz-gui/Cargo.toml
```

For the Windows recipes, initialize a new evidence directory and resolve the data roots. Both output directories are under Git-ignored paths. Use `--release` for `wz` on Windows while debug `wz.exe` overflows the 1 MiB main-thread stack (Issue #30).

```powershell
$repo = (Get-Location).Path
$data = if ($env:WZ_DATA_ROOT) { $env:WZ_DATA_ROOT } else { 'C:/Nexon/Maple/Data' }
$data = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($data)
$base = Join-Path $data 'Base/Base_000.wz'
$map = Join-Path $data 'Map/Map/Map1/Map1_000.wz'
$run = Join-Path $repo ("target/verify/" + [guid]::NewGuid().ToString('N'))
$work = Join-Path $run 'scratch'
New-Item -ItemType Directory -Path $work -Force | Out-Null
$cli = Join-Path $repo 'target/release/wz.exe'
$gui = Join-Path $repo 'crates/wz-gui/target/debug/wz-gui.exe'
git rev-parse HEAD > (Join-Path $run 'revision.txt')
git status --short > (Join-Path $run 'working-tree.txt')
```

The executable paths assume Cargo's default target directories. If configured otherwise, resolve the paths from the build's `cargo metadata --no-deps --format-version 1` output for each manifest. On macOS or Linux use the same Cargo commands, omit the `.exe` suffix, and adapt the PowerShell recipes or run them in PowerShell 7. The GUI needs a native desktop session and a working graphics backend. See the repository's [Linux GUI CI recipe](../../../.github/workflows/differential-ci.yml) for Xvfb.

CLI invocations are short-lived and need no daemon, auth, or writable game data. For interactive GUI work, launch the built `wz-gui` binary and wait for the **WzComparerR2-Rust GUI** window with its top **열기 (Ctrl+O)** button. On Windows use `$guiProcess = Start-Process -FilePath $gui -WorkingDirectory $work -PassThru` and retain that process handle. Use the configured `WZ_DATA_ROOT` when a feature needs sibling archives. The shell's fallback above only resolves fixture paths. Use read-only game inputs and put outputs under `$run`. For actions that save preferences or touch external paths, first verify those destinations are disposable. Drive only a window started by the run.

## Doctor

Run the applicable checks before driving and whenever startup looks wrong.

```powershell
& $cli --help
if ($LASTEXITCODE -ne 0) { throw 'wz help failed' }
Get-Item -LiteralPath $base
```

For the map recipes check `Get-Item -LiteralPath $map`. For an interactive GUI session run `Get-Process -Id $guiProcess.Id | Select-Object Id, Path, MainWindowTitle` and check that the path is the binary you built and the title is the expected GUI title. Confirm the top **열기 (Ctrl+O)** button is usable. If a fixture, window, or graphics backend is missing, record that blocker for the affected journey.

## Drive

Use the exact entry point and assertions in the feature map. Use native desktop automation for interactive journeys and capture the actual window and resulting state. The existing `--smoke` mode starts the native application and exercises loading and rendering automatically. It bypasses the file picker and regular panel interactions. Use the CLI where the map specifies it.

For upstream release parity on Windows, follow the [release parity procedure](../../../docs/release-parity-testing.md). Compare the affected outputs against both named releases and record the release tags. Keep fixture hashes and output files with the run. Review [known differences](../../../docs/known-bugs.md) when interpreting mismatches.

## Evidence

Keep proof under `target/verify/<run-id>/`. Capture the feature ID, entry point, input, action, resulting state, and any skipped assertions. For CLI keep the command, stdout, stderr, and exit code. For GUI keep the action sequence and screenshots of the resulting state. Record the identity of input files with their paths and hashes when comparing across platforms. Check exported files or persisted settings independently. Exercise production entry points and use mocks only at existing external boundaries. For dry runs, observe the files and external effects relevant to the action.

## Cleanup

Close your own GUI window. If it hangs, stop only the process handle returned by your launch. The CLI exits after each invocation. Remove only the run's `scratch` folder and restore any environment overrides. On Windows verify the resolved deletion target first.

```powershell
if (Test-Path -LiteralPath $work) {
    $scratch = (Resolve-Path -LiteralPath $work).Path
    if ($scratch -cne (Join-Path $run 'scratch')) { throw 'Unexpected scratch path' }
    Remove-Item -LiteralPath $scratch -Recurse -Force
}
Get-ChildItem -LiteralPath $run
```

## Helpers

Use the repository's built-in GUI smoke flag and release parity script through the invocations above and in the feature map.

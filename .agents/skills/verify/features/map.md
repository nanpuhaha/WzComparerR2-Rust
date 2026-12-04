# Render maps

Users select an image in a map archive and inspect the rendered scene and minimap.

## Sub-features

- `map-desktop` loads and renders a selected map from the native tree.
- `map-smoke` loads a real map in the native binary and reports rendering milestones.

## How to get to it (user POV)

Open `$map` with the top **열기 (Ctrl+O)** button, expand the archive tree, and select a map `.img` entry. Inspect the viewport and the **미니맵** section of the inspector.

## Driving it with the desktop and native smoke mode

- **Desktop.** Record the selected map ID and capture the rendered viewport and minimap. When the task affects navigation, exercise the actual controls and record the resulting viewport or map ID.
- **Scripted smoke on Windows.** Run the built binary against `$map` with a bounded wait. Redirect temporary reports to the disposable scratch directory.

  ```powershell
  $oldTemp = $env:TEMP
  $oldTmp = $env:TMP
  try {
      $env:TEMP = $work
      $env:TMP = $work
      "wz-gui --smoke `"$map`"" > (Join-Path $run 'map.command.txt')
      $process = Start-Process -FilePath $gui -ArgumentList @('--smoke', ('"{0}"' -f $map)) -WorkingDirectory $work -RedirectStandardOutput (Join-Path $run 'map.stdout.txt') -RedirectStandardError (Join-Path $run 'map.stderr.txt') -PassThru
      $null = $process.Handle
      if (-not $process.WaitForExit(120000)) {
          Stop-Process -InputObject $process -ErrorAction SilentlyContinue
          'timeout after 120 seconds' > (Join-Path $run 'map.exit.txt')
          throw 'GUI smoke timed out'
      }
      $exitCode = $process.ExitCode
      $exitCode > (Join-Path $run 'map.exit.txt')
      $log = Get-Content -LiteralPath (Join-Path $run 'map.stdout.txt') -Raw
      if ($exitCode -ne 0 -or $log -notmatch 'SMOKE OK: map loaded=true minimap=true' -or $log -notmatch 'SMOKE OK: viewport texture produced' -or $log -match 'SMOKE FAIL:') {
          throw 'GUI smoke assertions failed'
      }
  } finally {
      $env:TEMP = $oldTemp
      $env:TMP = $oldTmp
  }
  ```

## Gotchas

- An exit code of zero alone can occur when the archive load closes the window early.
- A missing GPU adapter produces a separate skip marker. For GPU-specific proof require the expected sprite hash and backend. For worldmap work, capture the actual worldmap interaction or check the corresponding smoke marker if its scope suffices.

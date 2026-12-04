# Open and inspect archives

Users open WZ archives in the desktop app and inspect the archive tree. The CLI provides format detection and tree listing.

## Sub-features

- `archive-open` opens an archive from the top menubar button.
- `archive-inspect` displays tree entries and selected node properties.
- `archive-cli-detect` reports the detected format and header data.
- `archive-cli-tree` lists archive entries.

## How to get to it (user POV)

Click **열기 (Ctrl+O)** in the top menubar. In the terminal use `wz detect` or `wz tree`.

## Driving it with the desktop and wz CLI

- **Desktop open and inspect.** Click **열기 (Ctrl+O)**, open `$base`, wait for the tree to populate, expand a directory, and select a node. Capture the archive name, expanded entries, and the selected node's inspector.
- **CLI detect.** Run this against the fixture in Doctor.

  ```powershell
  $stdout = Join-Path $run 'detect.json'
  $stderr = Join-Path $run 'detect.stderr.txt'
  "wz detect `"$base`" --json" > (Join-Path $run 'detect.command.txt')
  & $cli detect $base --json > $stdout 2> $stderr
  $exitCode = $LASTEXITCODE
  $exitCode > (Join-Path $run 'detect.exit.txt')
  if ($exitCode -ne 0) { throw "wz detect exited $exitCode" }
  $result = Get-Content -LiteralPath $stdout -Raw | ConvertFrom-Json
  if ($result.error -or -not $result.profile -or $result.fileSize -ne (Get-Item -LiteralPath $base).Length -or $result.dirStartPosition -lt 0) {
      throw 'Invalid archive detection result'
  }
  $result
  ```

- **CLI tree.** Run `& $cli tree $map --json`. Capture exit code and JSON. For the Map1 fixture require a `root` array with an image entry named `100000000.img` at a positive offset.

## Gotchas

- Format detection may return a JSON `error` while the process exits zero.
- Do not pass `--shallow` to `wz tree` on `legacy-poc` while `DirTreeParser::read_root_only` omits seeking to `dir_start` and fails with a root-block parse error.
- On `legacy-poc`, the `Ctrl+O` keyboard shortcut is not wired and the GUI file dialog opens WZ archives via `WzArchive::open`. Cover MS fixtures through the release parity script or the `release_ms_inventory` example.

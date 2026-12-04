# Compare WZ and MS inventories with both releases

Run on Windows with the .NET 8 SDK and desktop runtime. Extract one Kagamia and one seotbeo release to separate directories. Use the directories containing `WzComparerR2.dll` and record the release tags. The probe reads `WzComparerR2.WzLib.dll` from each release.

Build the CLI and the MS inventory example in the checkout you want to compare.

```powershell
cargo build --locked --release -p wz-cli --bin wz
cargo build --locked --release -p wz-core --example release_ms_inventory
```

Point `$data` to a read-only fixture directory containing `String/String_000.wz` and `Packs/Mob_00000.ms`. Use `-WzFixture` and `-MsFixture` to select other files. Point `$seotbeo` and `$kagamia` to the extracted applications. Run the comparison from the repo root.

```powershell
powershell -NoProfile -File scripts/test-release-parity.ps1 -DataRoot $data -SeotbeoDir $seotbeo -KagamiaDir $kagamia -WzExe target/release/wz.exe -MsInventoryExe target/release/examples/release_ms_inventory.exe
```

Rust reads the WZ root entries from `wz tree --json` through the CLI and the MS entry table through the example. The script avoids `--shallow` on `legacy-poc` while `DirTreeParser::read_root_only` omits seeking to `dir_start`. The .NET probe reads the same fixtures through each release's WzLib. The comparison sorts names ordinally and preserves duplicates, so both names and counts must agree. For MS, it uses paths relative to the archive root with forward slashes.

Keep the evidence directory printed by the script. It contains the observed inventories, stderr logs, and `comparison.json` with fixture and binary hashes. Exit 0 means both inventories matched both releases. Differences exit 1 and retain the report, including any Rust read error. Setup and upstream probe errors stop the run.

For a before-and-after check, repeat the run with the candidate binaries and pass `-BaselineReport <path-to-baseline-comparison.json>`. This mode verifies the fixture and release hashes, the release inventories, and the Rust inventories or read errors. It still reports each release difference. Record both checkout SHAs and consult [known differences](known-bugs.md) when a release differs.

Use the [manual C# source comparison](differential.md) for the synthetic corpus. Run GUI smoke or interactive checks separately when a change affects desktop behavior.

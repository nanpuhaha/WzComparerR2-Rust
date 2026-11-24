# Fuzz seed corpus

Committed, deliberately. Each file here is an input that reached a parser path
no mutation of `samples/Sample.wz` could reach, kept so `cargo fuzz run` starts
from coverage instead of from zero and so a fixed input stays reproducible after
the tool's random seed changes.

- `read_wz/Sample.wz` — the one real PKG1 archive in the repository.
- `read_ms/oom-*` — a 9-byte MS header block declaring `entry_count = 721431040`.
  Feeding it produces a ~75 GiB `Vec::with_capacity` request that aborts the
  process. It is the reduced reproducer for `ms.rs`'s unchecked entry count, and
  it is committed for the same reason a panic regression test is.

`corpus/`, `artifacts/` and `target/` stay ignored: those are machine-generated
and are not reviewable.

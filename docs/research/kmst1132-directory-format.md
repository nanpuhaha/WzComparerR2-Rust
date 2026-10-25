# KMST1132+ PKG1: encver removal, directory entries, string references, offsets

Research for issue #4 (parent map #2). Question: how does the reference C# code handle
encver removal, the directory entry format, string-reference node types and the offset
calculation — and why does `wzfile::detect_pkg1_version` fail on `_Canvas_042.wz`?

## Sources and caveat

The C# WZ-Dumper does not carry its own WZ parser. The Xterminatorz/WZ-Dumper tree on
GitHub has only UI/extractor `.cs` files and uses the `WzComparerR2.WzLib` package.
`PROJECT_STATUS.md` cites `Wz_File.cs:134`, which is the same library family. The
`jwseo/WZ-Dumper` repo named in README.md is not reachable (404, probably private).
All citations below are therefore from the primary upstream:
**Kagamia/WzComparerR2 @ `621251801cb14a423ad6737d3cdeabb616b1635c`** (master at research time),
directory `WzComparerR2.WzLib/`. Permalink base:
`https://github.com/Kagamia/WzComparerR2/blob/621251801cb14a423ad6737d3cdeabb616b1635c/WzComparerR2.WzLib/`

Line numbers differ from the fork the project status mentions: the "POC" comment for KMST1206
is at `Wz_File.cs:123` here, not `:134`. Treat the fork's numbers as a different snapshot.

## TL;DR (answers to "why does it fail?")

1. **Rust reads an extra `u32` per directory entry.** C# reads *one* `u32`, the hashed
   offset. The "offset position" is the *current stream position*, not a stored field
   (`Wz_File.cs:492-493`; pre-read `WzPreReadProvider.cs:94-95`). Rust's `preread_level`
   and `read_level` do `offset_pos = r.read_u32()` and then `hashed_offset = r.read_u32()`
   (`crates/wz-core/src/wzfile.rs:118-119` and `:248-249`). That makes each entry 4 bytes
   too long. The parse "reads 34 entries and walks off the end", or fails offset
   validation, whichever reading of the header is used. The synthetic fixture in
   `wzfile.rs` (~`:353`) writes both `u32`s too, so it passes by matching the bug.
   This is the most likely root cause. It is unverified against the real 507 MB file,
   which is not on this machine.
2. **For `22 00 01 04 f0 ef ...` the C# sniff says encver is present.** The first two
   bytes read as `u16` LE = 0x0022 = 34, which is `<= 0xFF`, so `encverMissing = false`
   (`Wz_File.cs:170-199`). The directory starts at `headerSize + 2 = 62`, and the bytes
   there decode cleanly as `count=1, type=0x04 (inline-name image), name = ASCII, length 16`
   (`f0` is sbyte -16). The earlier reading "34 entries, node type 0x00" is the wrong one:
   type 0 is not a valid node type. So `encver = 34`, and the version comes from the
   normal iterator rather than the fixed 777. Rust's `dir_start = header_size + 2` is
   already right for this file.
3. KMST1132+ files with the field removed are the case where the sniff says "missing".
   Then the version is fixed at 777 and string references need `+2` (details below).

## 1. Header and encver removal (`Wz_File.cs:112-219`)

- PKG1 header: signature (4 chars) `:120`, `dataSize` int64 `:156`, `headerSize` int32 `:157`,
  copyright = `headerSize - position` chars `:158`.
- Comment `:162-164`: "Since KMST1132, wz removed the 2 bytes encver, and use a fixed wzver '777'."
- Sniff `:165-197`:
  - If `dataSize >= 2`, seek to `headerSize` and read `UInt16` as `encver` (`:169-170`).
  - `encver > 0xFF` means missing (`:172-175`). A real encver is always below 256.
  - `encver == 0x80` is an ambiguous case (`:176-191`). If the first byte is `0x80` and the
    data is a compressed int (property count) that is a nonzero multiple of 256 and
    `<= 0xFFFF`, the field is missing.
  - If `dataSize < 2`, missing (`:193-197`).
  - Otherwise, present.
- `dataStartPos = headerSize + (encverMissing ? 0 : 2)` (`:199`). This becomes
  `Wz_Header.DirStartPosition` (`Wz_Header.cs:32,89`; ctor `Wz_Header.cs:37-46` sets
  `Wz_Capabilities.EncverMissing`, `Wz_Capabilities.cs:13`).
- Note there is no way to tell a small real encver from a small entry count followed
  by a zero byte beyond the 0x80 special case. The reference accepts that ambiguity.
  Rust's retry-both-readings (`Header::without_encver`) is a superset of what C# does.

## 2. Version selection (hash version)

- `Pkg1Profile.CreateVersionIterator` (`WzVersionProfile.cs:221-225`): if `IsEncverMissing`
  use `Pkg1VersionIterator.CreateFixed(777)`, else iterate versions matching `EncryptedVersion`.
- `Pkg1VersionIterator` (`WzVersionVerifier.cs:27-103`):
  - Loop is `for (i = startVersion + 1; i < short.MaxValue; i++)` with `startVersion = -1`,
    so **0..32766** (`:90`). Rust's 1..=32767 differs at both ends (minor).
  - Match test `CalcEncryptedVersion(hash) == encver` (`:93`).
  - `CalcEncryptedVersion = 0xFF ^ b3 ^ b2 ^ b1 ^ b0` of the hash (`:67-74`).
- `ComputePkg1HashVersion` (`WzVersionHasher.cs:12-29`): for each decimal digit char `c` of
  the version, `sum = (sum << 5) + c + 1`.
- Selection (`WzVersionVerifier.cs:580-624`, `WzFormatDetector.TryDetect`): for each
  candidate version, build the offset calc and run `ValidateOffsets` over the pre-read nodes.
  The first candidate that validates wins (`:603-619`).

## 3. Directory entry format (`Wz_File.cs:467-516`, pre-read `WzPreReadProvider.cs:63-111`)

The directory is read over a `PartialStream` starting at `DirStartPosition` (`Wz_File.cs:344-346`).

```
count      : compressed int32   (sbyte; -128 => int32 follows)        WzBinaryReader.cs:47-51
repeat count times:
  nodeType : u8
    0x02 -> name = string reference: i32 ref, resolved via ReadStringAt   Wz_File.cs:478-481
    0x03 -> directory, inline name: ReadString(key)                        :482-485
    0x04 -> image, inline name: ReadString(key)                            :482-485
    else -> throw "Unknown type"                                            :486-487
  size     : compressed int32
  checksum : compressed int32
  hashedOffset : u32          <-- position of this field = "pos", NOT stored  :492-493
```

- Image nodes are types 0x02 and 0x04 (`:497-506`); directories are 0x03 (`:508-513`).
- A directory's own entry block is read *after* all entries of its parent. `ReadDirTree` only
  queues directories in `dirs`, and `GetDirTree` recurses into them afterwards (`:420-427`).
  The pre-read does the same (`WzPreReadProvider.cs:109-110`). Rust already mirrors this.
- Inline strings: `ReadString` (`WzBinaryReader.cs:96-119`): sbyte `< 0` is ASCII (length `-n`, or
  int32 if -128); `> 0` is UTF-16LE (length `n`, or int32 if 127); `0` is empty. The bytes are
  decrypted with the key stream, then masked (`byte ^ (0xAA + i)` for ASCII, per
  `MathHelper.DecodeWzStringAscii`, `WzBinaryReader.cs:165-201`; UTF-16 mask `:203-234`).
- `Pkg2` (PKG2 randomised headers) uses other string readers (`ReadPkg2DirString`,
  `WzBinaryReader.cs:121-161`) and a different loop (`Wz_File.cs:518-592`). That is out of
  scope here; PKG1 does not use them.

## 4. String-reference node type (0x02) — "names as indices into a string table"

- Name read: `reader.ReadStringAt(reader.ReadInt32() + stringOffAdd, cryptoKey)` (`Wz_File.cs:479-480`).
- `stringOffAdd = EncverMissing ? 2 : -1` (`Wz_File.cs:479`).
- `ReadStringAt` (`WzBinaryReader.cs:267-278`) saves the position, seeks to the offset *in the
  reader's own stream (directory window)*, calls `ReadString`, and restores the position. It also
  caches by offset in an `IWzStringPool` (`:269-272`).
- So the target is **relative to `DirStartPosition`** (the window start), plus the addend. It is
  not an index into a separate table: it is a byte offset to an ordinary inline string that
  appears elsewhere in the directory data.
- The same convention appears for in-image string refs: `ReadImageObjectTypeName` flag `0x1B`
  and `ReadImageString` flag `0x01` add `StringReferenceOffsetBytes` (`WzBinaryReader.cs:236-265`).
- During the pre-read the 0x02 name is skipped; only the `i32` is consumed
  (`WzPreReadProvider.cs:73-75`).
- Rust's `TYPE_STRING_REF_IMAGE` handling (`wzfile.rs:~230-236`) matches this, including the
  `+2` / `-1` addend (`wzfile.rs:~63-70`).

## 5. Offset calculation

`Pkg1OffsetCalc` (`WzOffsetCalc.cs:70-93`), constructed as `new Pkg1OffsetCalc((uint)header.HeaderSize,
hashVersion)` (`WzVersionProfile.cs:250`):

```
offset = filePos - headerLen          // headerLen = header.HeaderSize (60), NOT dirStart
offset = ~offset
offset *= hashVersion
offset -= 0x581C3F6D
offset = ROL32(offset, offset & 0x1F)
offset ^= hashedOffset
offset += headerLen * 2
```

- `filePos` is the **absolute file position of the hashed-offset field** (`Wz_File.cs:492`
  `(uint)this.fileStream.Position` — the underlying stream, not the `PartialStream`; and
  pre-read `WzPreReadProvider.cs:94`).
- The result is an absolute offset of the image payload (or the sub-directory entry block).
- No difference in the formula for encver-missing files; only the version (777) and the
  string addend (+2) change.
- Validation (`WzVersionVerifier.cs:709-752`, `ValidateOffsets`), for each node:
  - Image (0x02/0x04): `offs >= dirEndPosition`, `dataLength >= 0`, `offs + dataLength <= fileLen`.
  - Directory (0x03): `offs >= dirStartPosition && offs + 1 <= dirEndPosition`
    (lines `:733`; the `allowLooseDirectoryOffsets` branch `:728-732` is PKG2-only).
  - After sorting the `[start, end)` ranges, no overlaps (`:741-749`).
  - `dirEndPosition` is the stream position after the whole recursive pre-read
    (`WzPreReadProvider.cs:53`). Rust's `validate_offsets` (`pkg1.rs:176-210`) matches this logic.

## Rust vs C# differences

| Aspect | C# (upstream) | Rust now | Verdict |
| --- | --- | --- | --- |
| Per-entry tail | `hashedOffset: u32` only; `pos` = stream position | reads `offset_pos: u32` *and* `hashed_offset: u32` (`wzfile.rs:118-119`, `:248-249`) | **bug, likely the blocker** |
| `offset_pos` value | absolute file position of the hashed field | stored raw u32 | derive from `dir_start + reader.pos()` before reading the field |
| encver sniff | `u16 > 0xFF` / 0x80 case | same (`header.rs:385-410`) | OK |
| Fixed version when missing | 777 | 777 (GLOSSARY) | OK |
| Version loop | `0..32766` | `1..=32767` | minor |
| String-ref addend | `+2` missing / `-1` present | same (`wzfile.rs:63-70`) | OK |
| Offset formula | `Pkg1OffsetCalc` | `pkg1_calc_offset` | not re-audited here; check against section 5 |

## Suggested next steps

1. Fix `preread_level` and `read_level`: read `hashed_offset` only, and take
   `offset_pos = dir_start + reader.pos()` (absolute) just before reading it.
2. Rebuild the single-level fixture so it writes one `u32`, and add a test using the
   real prefix `22 00 01 04 f0 ef ...` semantics (encver 34, one image entry).
3. Re-run `wzd info` on `_Canvas_042.wz`. If it still fails, then use the diagnose order from
   `PROJECT_STATUS.md` (candidate count, then `validate_offsets`).
4. Verify `pkg1_calc_offset` against section 5 line by line.

## Not covered / limitations

- The real 507 MB file was not available, so the hypothesis above is derived from code and the
  8 bytes quoted in the issue. It has not been run.
- `jwseo/WZ-Dumper` itself could not be read (not found), so the fork's exact `Wz_File.cs`
  could not be diffed against the upstream commit used here.

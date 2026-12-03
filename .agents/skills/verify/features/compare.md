# Compare archives

Users compare two archive versions and read an HTML report of the differences.

## Sub-features

- `compare-desktop` chooses inputs and output via Easy Compare.
- `compare-cli` generates the HTML report from the terminal.

## How to get to it (user POV)

Expand **비교 (Easy Compare)** in the desktop window. Use **New 파일 열기**, **Old 파일 열기**, and **폴더 선택**. The terminal entry point is `wz easy-compare OLD NEW --out DIR`.

## Driving it with the desktop and wz CLI

- **Desktop self-compare.** Choose `$map` for both file inputs and a new output folder under `$run`. Click **비교 시작** and wait for the status showing the generated index. Capture the input selections and the result, then open the index and check the report counts.
- **CLI self-compare.** Run `& $cli easy-compare $map $map --out (Join-Path $run 'easy-cli')`. Require exit zero and zero changed, added, and removed entries. Inspect the generated `index.html`, type page, and stylesheet.
- **Changed archives.** For changes to comparison logic, rerun with the actual old/new pair. Record expected changed, added, and removed entries and confirm the report links. Use both upstream releases when the expected behavior is release-dependent.

## Gotchas

- The CLI HTML comparison expects a non-Base archive.
- A self-comparison covers the unchanged case. Changed-file rendering requires a pair whose expected differences are known.

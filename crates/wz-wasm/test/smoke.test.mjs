/**
 * End-to-end test of the compiled wasm module under Node.
 *
 * Run after `wasm-pack build --target nodejs --out-dir pkg --release --out-name wz_core`:
 *
 *   node crates/wz-wasm/test/smoke.test.mjs
 *
 * This deliberately drives the *generated* JavaScript rather than calling Rust,
 * so it catches binding-level mistakes (wrong names, lifetime problems, byte
 * arrays that do not survive the JS boundary) that a Rust unit test cannot.
 */
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { dirname, join } from 'node:path';
import assert from 'node:assert/strict';

const here = dirname(fileURLToPath(import.meta.url));
const repo = join(here, '..', '..', '..');
const require = createRequire(import.meta.url);

let wasm;
try {
  wasm = require('../pkg/wz_core.js');
} catch {
  // Distinguish "not built" from "built under the wrong name". The lib target is
  // `wz_wasm` (renamed to fix a cargo rlib collision), and wasm-pack names the
  // artefact after the crate unless --out-name overrides it. See
  // docs/adr/0001-wasm-artefact-name.md.
  const built = existsSync(join(here, '..', 'pkg', 'wz_wasm.js'));
  console.error(
    built
      ? 'pkg/wz_core.js not found but pkg/wz_wasm.js is. The build was named ' +
        'from the Rust crate rather than from --out-name — rebuild with:\n' +
        '  wasm-pack build --target nodejs --out-dir pkg --release --out-name wz_core'
      : 'pkg/wz_core.js not found. Build it first:\n' +
        '  wasm-pack build --target nodejs --out-dir pkg --release --out-name wz_core'
  );
  process.exit(2);
}

const bytes = new Uint8Array(await readFile(join(repo, 'samples', 'Sample.wz')));
const archive = wasm.WzArchive.fromBytes(bytes, 'Sample.wz');

const tests = [];
const test = (name, fn) => tests.push([name, fn]);

test('reports archive metadata', () => {
  assert.equal(archive.headerLabel, 'PKG1 (v47)');
  assert.equal(archive.version, 776);
  assert.equal(archive.encryption, 'None');
  assert.equal(archive.imageCount, 2);
});

test('lists image names in order', () => {
  assert.deepEqual(Array.from(archive.imageNames()), ['Flat.img', '100.img']);
});

test('flattens the node tree in document order', () => {
  const nodes = archive.flattenImage(0);
  assert.equal(nodes.length, 14);

  const byPath = new Map(nodes.map((n) => [n.path, n]));
  assert.equal(byPath.get('Flat.img/name').value, 'hello');
  assert.equal(byPath.get('Flat.img/count').value, '1234');

  // The float must match the core's `0.0########` format, not JS's own.
  assert.equal(byPath.get('Flat.img/ratio').value, '0.5');
  assert.equal(byPath.get('Flat.img/flag').value, 'True');

  assert.equal(byPath.get('Flat.img/nested/deep').value, 'value');
  assert.equal(byPath.get('Flat.img/nested/deep').type, 'string');
});

test('flags canvases so a viewer can fetch their bytes', () => {
  const nodes = archive.flattenImage(0);
  const canvases = nodes.filter((n) => n.isCanvas);
  assert.equal(canvases.length, 1);
  assert.equal(canvases[0].path, 'Flat.img/icon');
  assert.equal(canvases[0].type, 'canvas');
});

test('decodes a canvas to a valid PNG', () => {
  const png = archive.canvasPng(0, 'icon', 0);
  assert.ok(png instanceof Uint8Array);
  // PNG signature.
  assert.deepEqual(Array.from(png.slice(0, 8)), [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  // IHDR dimensions, big-endian at byte 16.
  const view = new DataView(png.buffer, png.byteOffset, png.byteLength);
  assert.equal(view.getUint32(16), 2);
  assert.equal(view.getUint32(20), 2);
});

test('serialises one image to XML', () => {
  const xml = archive.imageXml(0);
  assert.ok(xml.startsWith('<?xml version="1.0" encoding="utf-8"?>'));
  assert.ok(xml.includes('<string name="name" value="hello"></string>'));
  // The float must keep the core's `0.0########` format through this path too.
  assert.ok(xml.includes('<float name="ratio" value="0.5"></float>'));
  // A UOL stays a reference rather than being inlined.
  assert.ok(xml.includes('<uol name="alias" value="icon"></uol>'));
});

test('XML and canvas PNG from wasm match the native dumper byte for byte', async () => {
  // The whole point of the port is output parity, so compare against `wzd dump`
  // rather than only against hard-coded expectations.
  const { execFileSync } = await import('node:child_process');
  const { mkdtempSync, readFileSync, existsSync } = await import('node:fs');
  const { tmpdir } = await import('node:os');

  const exeName = process.platform === 'win32' ? 'wzd.exe' : 'wzd';
  const wzd = join(repo, 'target', 'debug', exeName);
  if (!existsSync(wzd)) {
    console.log('      (skipped: run `cargo build -p wz-cli` to enable)');
    return;
  }
  const out = mkdtempSync(join(tmpdir(), 'wz-parity-'));
  execFileSync(wzd, ['dump', join(repo, 'samples', 'Sample.wz'), '-o', out, '-a'], { encoding: 'utf8' });

  // Mirrors the native layout quirk: the image directory repeats the image name.
  const nativeXml = readFileSync(join(out, 'Sample.wz', 'Sample.wz', 'Flat.img.xml'), 'utf8');
  assert.equal(archive.imageXml(0), nativeXml, 'wasm XML differs from wzd dump');

  // Assert byte-for-byte asset parity for decoded canvas PNG
  const nativePng = readFileSync(join(out, 'Sample.wz', 'Sample.wz', 'Flat.img', 'Flat.img', 'icon.png'));
  const wasmPng = Buffer.from(archive.canvasPng(0, 'icon', 0));
  assert.ok(wasmPng.equals(nativePng), 'wasm canvas PNG differs from wzd dump');
});

test('serialises one image to a single JSON document', () => {
  const json = archive.imageJson(0);
  const parsed = JSON.parse(json);
  assert.ok(parsed, 'output must be valid JSON');
});

test('raises a JS error for a missing node', () => {
  assert.throws(() => archive.canvasPng(0, 'no_such_canvas', 0));
});

test('raises a JS error for an out-of-range image', () => {
  assert.throws(() => archive.imageXml(99));
});

let failed = 0;
for (const [name, fn] of tests) {
  try {
    fn();
    console.log(`  ok  ${name}`);
  } catch (e) {
    failed += 1;
    console.error(`FAIL  ${name}\n      ${e.message}`);
  }
}
console.log(`\n${tests.length - failed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);
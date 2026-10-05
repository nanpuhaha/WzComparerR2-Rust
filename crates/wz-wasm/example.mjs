/**
 * Node.js example: read a WZ archive without touching the Rust toolchain.
 *
 *   npm install          # in this directory, if you have not already
 *   npx wasm-pack build --target nodejs --out-dir pkg ../crates/wz-wasm
 *   node example.mjs samples/Sample.wz
 *
 * `wasm-pack` is not vendored; install it with `cargo install wasm-pack` if you
 * would rather not go through `npx`.
 */
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';

const require = createRequire(import.meta.url);
const wasm = require('./pkg/wz_core.js');

const path = process.argv[2] ?? 'samples/Sample.wz';
const bytes = await readFile(path);

const archive = wasm.WzArchive.fromBytes(new Uint8Array(bytes), 'Sample.wz');

console.log(`${path}`);
console.log(`  header     ${archive.headerLabel}`);
console.log(`  version    ${archive.version}`);
console.log(`  encryption ${archive.encryption}`);
console.log(`  images     ${archive.imageCount}`);

for (const [index, name] of archive.imageNames().entries()) {
  const nodes = archive.flattenImage(index);
  const canvases = nodes.filter((n) => n.isCanvas);
  console.log(`\n${name}: ${nodes.length} node(s), ${canvases.length} canvas(es)`);

  for (const node of nodes.slice(0, 8)) {
    const value = node.value === undefined ? '' : ` = ${node.value}`;
    console.log(`  ${node.type.padEnd(8)} ${node.path}${value}`);
  }

  for (const canvas of canvases) {
    // `path` is relative to the image root, so strip the leading image segment.
    const nodePath = canvas.path.split('/').slice(1).join('/');
    const png = archive.canvasPng(index, nodePath, 0);
    console.log(`  png ${nodePath}: ${png.length} byte(s)`);
  }
}
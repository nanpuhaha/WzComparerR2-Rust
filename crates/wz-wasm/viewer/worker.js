/**
 * Parsing worker for the browser viewer.
 *
 * Everything expensive lives here so the page stays responsive: `fromBytes`,
 * `flattenImage`, `imageXml` and `canvasPng` are all synchronous and block for
 * as long as the archive takes. The main thread only ever receives plain
 * records and byte buffers.
 *
 * The wasm module URL is passed in rather than imported statically, because it
 * lives in a build directory (`pkg-web/`) whose location the viewer does not
 * control — see ADR 0001 for why that directory is not named after the crate.
 */

let wasm = null; // { WzArchive }
let archive = null;
const serialised = new Map(); // imageIndex -> { xml, json }

self.onmessage = async (event) => {
  const msg = event.data;
  try {
    switch (msg.type) {
      case 'open':
        await open(msg);
        break;
      case 'image':
        sendImage(msg);
        break;
      case 'serialise':
        sendSerialised(msg);
        break;
      case 'asset':
        sendAsset(msg);
        break;
      default:
        throw new Error(`unknown request '${msg.type}'`);
    }
  } catch (e) {
    // Rust errors arrive as JS `Error`s via `to_js_err`; `message` is the only
    // field that survives the boundary, so it is all we can show the user.
    self.postMessage({
      type: 'error',
      id: msg?.id ?? null,
      message: e && e.message ? e.message : String(e),
    });
  }
};

async function open({ id, name, bytes, moduleUrl }) {
  wasm = await import(moduleUrl);
  // `init` MUST be called with no argument here.
  //
  // Its parameter is the *wasm binary* source, not the JS module: wasm-bindgen
  // fetches whatever it is given and hands it straight to
  // `WebAssembly.instantiate`. Passing the `.js` URL therefore fetches the
  // JavaScript and fails with "expected magic word 00 61 73 6d, found 2f 2a 20
  // 40" — which is `/* @`, the first bytes of the generated glue. Called with
  // nothing, it resolves `wz_core_bg.wasm` relative to `import.meta.url`,
  // which is correct by construction and cannot drift when the artefact is
  // renamed (ADR 0001).
  //
  // `init` fetches, so this only works over http(s); `file://` fails with
  // "fetch failed". The viewer must be served, not opened directly.
  await wasm.default();

  const file = bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes);
  archive = wasm.WzArchive.fromBytes(file, name);
  serialised.clear();

  self.postMessage({
    type: 'opened',
    id,
    archive: {
      headerLabel: archive.headerLabel,
      version: archive.version,
      encryption: archive.encryption,
      imageCount: archive.imageCount,
      // `Array.from` rather than spreading: a JS array from wasm-bindgen can be
      // large, and this keeps the structured clone honest about its contents.
      imageNames: Array.from(archive.imageNames()),
      engineVersion: wasm.version(),
    },
  });
}

/** Flatten one image's tree. Sent per image, not all at once, so opening a
 *  large archive stays O(one image) rather than O(whole archive). */
function sendImage({ id, index }) {
  self.postMessage({ type: 'image', id, index, nodes: archive.flattenImage(index) });
}

async function sendSerialised({ id, index, format }) {
  const key = index;
  let entry = serialised.get(key);
  if (!entry) {
    // Both forms are produced once per image and reused for every node
    // selection inside it: `imageXml` re-walks the whole tree on each call.
    entry = { xml: archive.imageXml(index), json: archive.imageJson(index) };
    serialised.set(key, entry);
  }
  const text = format === 'json' ? entry.json : entry.xml;
  const payload = format === 'json' ? JSON.stringify(JSON.parse(text)) : text;
  self.postMessage({ type: 'serialised', id, index, format, text: payload });
}

function sendAsset({ id, index, nodePath, page }) {
  const png = archive.canvasPng(index, nodePath, page ?? 0);
  // Copy out of wasm linear memory before transferring: the view aliases
  // memory that a later call can grow or reuse.
  const copy = new Uint8Array(png.byteLength);
  copy.set(png);
  self.postMessage({ type: 'asset', id, kind: 'canvas', bytes: copy.buffer }, [copy.buffer]);
}
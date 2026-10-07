/**
 * Browser test for the viewer. Real Chrome, real DOM, real Web Worker, real
 * `--target web` wasm.
 *
 * Why this is not Playwright or Puppeteer: neither is available here, and adding
 * a dev dependency the CI runners would also need to download is a bigger call
 * than this project should make unilaterally. CDP over a WebSocket is enough to
 * navigate, set a file into `<input type=file>`, read the DOM and send keys.
 * Node's built-in WebSocket (no package) does the transport.
 *
 * Covers what `test/smoke.test.mjs` structurally cannot: the Node smoke test
 * loads `--target nodejs`, which has no `init()` and no fetch. The web target's
 * `init()` fetches the `.wasm`, so "the bindings work in a browser" was an
 * untested claim until this file.
 *
 * Skips (exit 0, loudly) when no browser is found, so the job does not turn
 * red on a runner without Chrome. Point WZ_TEST_BROWSER at a binary to force it.
 *
 *   node crates/wz-wasm/viewer/browser.test.mjs
 */
import { spawn } from 'node:child_process';
import { mkdtemp, readFile, rm } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { dirname, join, resolve } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, '..', '..', '..');

// ---- locate a browser -----------------------------------------------------

const CANDIDATES = [
  process.env.WZ_TEST_BROWSER,
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  'C:/Program Files (x86)/Google/Chrome/Application/chrome.exe',
  'C:/Program Files/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/usr/bin/chromium-browser',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
].filter(Boolean);

const browser = CANDIDATES.find((p) => existsSync(p));
if (!browser) {
  console.log(`  skip  no browser found (looked at ${CANDIDATES.length} paths)`);
  console.log('        set WZ_TEST_BROWSER to run these');
  process.exit(0);
}

// ---- CDP plumbing ---------------------------------------------------------

class Cdp {
  constructor(ws) {
    this.ws = ws;
    this.id = 0;
    this.pending = new Map();
    this.listeners = new Map();
    ws.addEventListener('message', (event) => {
      const msg = JSON.parse(event.data);
      if (msg.id !== undefined) {
        const entry = this.pending.get(msg.id);
        this.pending.delete(msg.id);
        if (msg.error) entry.reject(new Error(`${msg.error.message} (${entry.method})`));
        else entry.resolve(msg.result);
      } else {
        for (const fn of this.listeners.get(msg.method) ?? []) fn(msg.params);
      }
    });
  }

  send(method, params = {}, sessionId) {
    const id = ++this.id;
    this.ws.send(JSON.stringify({ id, method, params, sessionId }));
    return new Promise((res, rej) => this.pending.set(id, { resolve: res, reject: rej, method }));
  }

  on(method, fn) {
    if (!this.listeners.has(method)) this.listeners.set(method, []);
    this.listeners.get(method).push(fn);
  }
}

const profile = await mkdtemp(join(tmpdir(), 'wz-chrome-'));
const child = spawn(
  browser,
  [
    '--headless=new',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-gpu',
    '--window-size=1400,900',
    'about:blank',
  ],
  { stdio: ['ignore', 'pipe', 'pipe'] }
);

// The chosen port is only knowable after launch. Chrome writes it to
// `DevToolsActivePort` in the profile dir; scraping stderr for "DevTools
// listening on" also works but depends on stderr not being swallowed.
const portFile = join(profile, 'DevToolsActivePort');
const port = await (async () => {
  const deadline = Date.now() + 30_000;
  while (Date.now() < deadline) {
    try {
      const [line, wsPath] = (await readFile(portFile, 'utf8')).split('\n');
      if (line && wsPath) return { port: line.trim(), wsPath: wsPath.trim() };
    } catch {
      // not written yet
    }
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error('browser did not write DevToolsActivePort');
})();

// The second line is the full ws path, which is the only reliable way to reach
// the browser endpoint: hand-assembling it is a guess about the browser's id.
const ws = new WebSocket(`ws://127.0.0.1:${port.port}${port.wsPath}`);
await new Promise((res, rej) => {
  ws.addEventListener('open', res, { once: true });
  ws.addEventListener('error', rej, { once: true });
});
const cdp = new Cdp(ws);

const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank' });
const { sessionId } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
const call = (method, params) => cdp.send(method, params, sessionId);

await call('Page.enable');
await call('Runtime.enable');
await call('DOM.enable');
// Any console error or uncaught exception fails the run at the end. A viewer
// that renders correctly while logging a TypeError is still broken.
const consoleErrors = [];
cdp.on('Runtime.consoleAPICalled', (p) => {
  if (p.type === 'error') {
    consoleErrors.push(p.args.map((a) => a.value ?? a.description ?? '?').join(' '));
  }
});
cdp.on('Runtime.exceptionThrown', (p) => {
  consoleErrors.push(`uncaught: ${p.exceptionDetails.exception?.description ?? p.exceptionDetails.text}`);
});

const evalIn = async (expression) => {
  const { result, exceptionDetails } = await call('Runtime.evaluate', {
    expression,
    awaitPromise: true,
    returnByValue: true,
  });
  if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text);
  return result.value;
};

const base = process.env.WZ_TEST_URL ?? 'http://127.0.0.1:8731';
const url = `${base}/viewer/index.html`;
const loaded = new Promise((res) => cdp.on('Page.loadEventFired', res));
await call('Page.navigate', { url });
await loaded;

/** Poll until `expression` is truthy; the worker round-trips are not instant. */
const until = async (expression, what, timeoutMs = 20_000) => {
  const deadline = Date.now() + timeoutMs;
  while (Date.now() < deadline) {
    if (await evalIn(`Boolean(${expression})`)) return;
    await new Promise((r) => setTimeout(r, 100));
  }
  throw new Error(`timed out waiting for ${what}`);
};

let passed = 0;
let failed = 0;
const check = async (name, fn) => {
  try {
    await fn();
    passed += 1;
    console.log(`  ok  ${name}`);
  } catch (e) {
    failed += 1;
    console.error(`FAIL  ${name}\n      ${e.message}`);
  }
};

const assert = (await import('node:assert/strict')).default;

// --- initial state ---------------------------------------------------------

// Asserts COMPUTED visibility, not the `hidden` attribute. Author `display`
// rules outrank the UA's `[hidden] { display: none }`, so an attribute-only
// check passes while every state renders stacked on top of each other. This is
// exactly the bug that shipped once in this file.
const visible = (id) =>
  evalIn(
    `(() => { const el = document.getElementById(${JSON.stringify(id)});` +
      ` return getComputedStyle(el).display !== 'none' && el.getClientRects().length > 0; })()`
  );

const onlyTheseVisible = async (id) => {
  const states = ['empty', 'loading', 'error', 'workspace'];
  const on = [];
  for (const s of states) if (await visible(s)) on.push(s);
  assert.deepEqual(on, [id], `expected only '${id}' on screen, saw: ${on.join(', ') || 'none'}`);
};

await check('starts showing only the empty state', async () => {
  await onlyTheseVisible('empty');
  assert.equal(await evalIn("document.getElementById('workspace').hidden"), true);
});

await check('the empty state is the only thing on screen, not stacked behind', async () => {
  // The regression this guards: four visible states at once, all `hidden` in the
  // DOM. An attribute assertion cannot see it; a client-rect count can.
  const shown = await evalIn(
    "['empty','loading','error','workspace'].filter(id => document.getElementById(id).getClientRects().length > 0)"
  );
  assert.deepEqual(shown, ['empty']);
});

await check('the web target fetches and instantiates its wasm', async () => {
  // Nothing loads until a file is chosen, so this asserts the precondition
  // instead: the worker script parsed, and the module + wasm are both reachable
  // over http. Loading them from file:// would fail with "fetch failed" — that
  // is the mistake this suite exists to catch.
  // The expression is a plain string, not a template literal: nesting one
  // inside the CDP `Runtime.evaluate` string silently truncates the value.
  const probe = await evalIn(
    "(async () => {" +
      " try {" +
      "   const js = await fetch('/pkg-web/wz_core.js');" +
      "   const w = await fetch('/pkg-web/wz_core_bg.wasm');" +
      "   const magic = Array.from(new Uint8Array(await w.arrayBuffer()).slice(0, 4));" +
      "   return { js: js.status, wasm: w.status, magic, mime: w.headers.get('content-type') };" +
      " } catch (e) { return { error: e.message }; }" +
      "})()"
  );
  if (probe.error) throw new Error(`fetch failed: ${probe.error}`);
  if (probe.js === undefined) throw new Error(`probe returned nothing: ${JSON.stringify(probe)}`);
  assert.equal(probe.js, 200, 'the JS glue must be served');
  assert.equal(probe.wasm, 200, 'the wasm binary must be served');
  assert.deepEqual(probe.magic, [0x00, 0x61, 0x73, 0x6d], 'the \\0asm magic word');
  assert.equal(probe.mime, 'application/wasm', 'wasm needs its own MIME type to stream-compile');
});

// --- load a real archive through the file input ----------------------------

await check('the worker parses an archive chosen from the file input', async () => {
  const { root } = await call('DOM.getDocument');
  const { nodeId } = await call('DOM.querySelector', { nodeId: root.nodeId, selector: '#file' });
  assert.ok(nodeId, '#file input must exist');
  await call('DOM.setFileInputFiles', {
    nodeId,
    files: [join(repo, 'samples', 'Sample.wz')],
  });
  await until("document.getElementById('workspace').hidden === false", 'workspace to appear');
  await onlyTheseVisible('workspace');
});

await check('the header shows the archive metadata', async () => {
  const meta = await evalIn("document.getElementById('meta').textContent");
  assert.match(meta, /PKG1 \(v47\)/);
  assert.match(meta, /2 image/);
});

await check('the image list is populated and marks the current image', async () => {
  const items = await evalIn(
    "Array.from(document.querySelectorAll('#images button')).map(b => [b.textContent, b.getAttribute('aria-current')])"
  );
  assert.deepEqual(items, [['Flat.img', 'true'], ['100.img', 'false']]);
});

await check('the tree renders as a real ARIA tree with roving tabindex', async () => {
  assert.equal(await evalIn("document.getElementById('tree').getAttribute('role')"), 'tree');
  const rows = await evalIn(
    "Array.from(document.querySelectorAll('#tree [role=treeitem]')).map(r => r.dataset.path)"
  );
  assert.ok(rows.includes('Flat.img'), 'root row missing');
  assert.ok(rows.includes('Flat.img/nested/deep'), 'nested row missing');
  const tabbable = await evalIn(
    "Array.from(document.querySelectorAll('#tree [role=treeitem]')).filter(r => r.tabIndex === 0).length"
  );
  assert.equal(tabbable, 1, 'exactly one tree row may be tabbable');
});

await check('children are NESTED in the DOM, not appended inline to their row', async () => {
  // A `div[role=treeitem]` is `display: flex`, so a child row appended to it
  // renders as a horizontal sibling of the name and value spans. The DOM query
  // still finds the row, so assertions on presence all pass while the tree looks
  // flat and overflows the pane. Only the parent relationship catches it.
  const structure = await evalIn(
    "Array.from(document.querySelectorAll('#tree [role=treeitem]')).map(r => {" +
      " const li = r.parentElement;" +
      " return { path: r.dataset.path, parentTag: li.tagName," +
      "          parentRole: li.getAttribute('role')," +
      "          childRows: Array.from(r.querySelectorAll('[role=treeitem]')).length }; })"
  );
  const withKids = structure.filter((s) => s.path.includes('/') && !s.path.slice(0, s.path.lastIndexOf('/')).includes('/'));
  for (const row of structure) {
    assert.equal(
      row.childRows,
      0,
      `${row.path} has ${row.childRows} row(s) inside itself; they belong in a sibling <ul role=group>`
    );
  }
  assert.ok(withKids.length > 0, 'expected at least one depth-1 node');
});

await check('the tree nests by depth instead of overflowing sideways', async () => {
  // Depth is proven by the `ul[role=group]` chain, and overflow by the row being
  // no wider than its pane.
  const depth = await evalIn(
    "(() => { const r = Array.from(document.querySelectorAll('#tree [role=treeitem]'))" +
      "  .find(x => x.dataset.path === 'Flat.img/nested/deep');" +
      " let d = 0, n = r;" +
      " while (n && n.id !== 'tree') { if (n.tagName === 'UL') d++; n = n.parentElement; }" +
      " return d; })()"
  );
  assert.ok(depth >= 2, `nested node should sit under nested <ul>s, depth was ${depth}`);

  const overflow = await evalIn(
    "(() => { const p = document.querySelector('.pane-tree');" +
      " return Array.from(document.querySelectorAll('#tree [role=treeitem]'))" +
      "   .filter(r => r.getBoundingClientRect().width > p.getBoundingClientRect().width + 1).length; })()"
  );
  assert.equal(overflow, 0, 'no tree row may be wider than its pane');
});

await check('the first row is focused so the keyboard is usable immediately', async () => {
  const focused = await evalIn("document.activeElement?.dataset?.path ?? null");
  assert.equal(focused, 'Flat.img');
});

// --- keyboard --------------------------------------------------------------

const press = async (key, code, keyCode) => {
  for (const type of ['keyDown', 'keyUp']) {
    await call('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode: keyCode });
  }
};

await check('ArrowDown moves the active row', async () => {
  const before = await evalIn("document.activeElement?.dataset?.path");
  await press('ArrowDown', 'ArrowDown', 40);
  const after = await evalIn("document.activeElement?.dataset?.path");
  assert.notEqual(after, before, 'active row did not move');
});

await check('ArrowUp moves it back', async () => {
  const before = await evalIn("document.activeElement?.dataset?.path");
  await press('ArrowUp', 'ArrowUp', 38);
  const after = await evalIn("document.activeElement?.dataset?.path");
  assert.equal(after, 'Flat.img');
});

await check('End jumps to the last row and still keeps one tabbable row', async () => {
  await press('End', 'End', 35);
  const after = await evalIn("document.activeElement?.dataset?.path");
  assert.notEqual(after, 'Flat.img');
  const tabbable = await evalIn(
    "Array.from(document.querySelectorAll('#tree [role=treeitem]')).filter(r => r.tabIndex === 0).length"
  );
  assert.equal(tabbable, 1);
});

await check('Enter selects the focused node and fills the detail pane', async () => {
  await press('Enter', 'Enter', 13);
  await until("document.getElementById('detail').hidden === false", 'detail pane');
  const path = await evalIn("document.getElementById('detail-path').textContent");
  assert.ok(path.length > 0, 'detail path must be filled');
  const type = await evalIn("document.getElementById('detail-type').textContent");
  assert.ok(type.length > 0, 'detail type must be filled');
});

// --- asset rendering -------------------------------------------------------

await check('selecting a canvas node decodes and displays a PNG', async () => {
  await evalIn(`(() => {
    const row = Array.from(document.querySelectorAll('#tree [role=treeitem]'))
      .find(r => r.dataset.path === 'Flat.img/icon');
    row.click();
  })()`);
  await until("document.getElementById('canvas-img').getAttribute('src')?.startsWith('blob:')", 'canvas blob');
  // Wait for the scale pass, which runs on the image's `load` event — a blob URL
  // exists before the bitmap has been decoded, so measuring `width` immediately
  // races the handler and reads the unzoomed 1:1 size.
  await until("document.getElementById('canvas-img').width >= 32", 'canvas to be scaled up');
  const img = await evalIn(`(() => {
    const el = document.getElementById('canvas-img');
    return { w: el.naturalWidth, h: el.naturalHeight, complete: el.complete,
             drawn: el.width, drawnH: el.height };
  })()`);
  // Natural dimensions only become non-zero once the browser actually decoded it,
  // so a blob URL alone is not proof the bytes were valid.
  assert.equal(img.w, 2, 'decoded width');
  assert.equal(img.h, 2, 'decoded height');
  // A 2x2 sprite must be scaled up to be visible; at 1:1 it is two pixels.
  assert.ok(img.drawn >= 32, `small sprites must be scaled up, drawn width was ${img.drawn}`);
  assert.equal(img.drawnH, img.drawn, 'aspect ratio must be preserved');
  assert.equal(await evalIn("document.getElementById('canvas-img').alt"), '');
});

await check('the XML panel is populated for the selected image', async () => {
  await until("document.getElementById('panel-xml').textContent.length > 0", 'xml panel');
  const xml = await evalIn("document.getElementById('panel-xml').textContent");
  assert.ok(xml.startsWith('<?xml version="1.0" encoding="utf-8"?>'));
});

await check('the XML/JSON tabs switch panels and move focus correctly', async () => {
  assert.equal(await evalIn("document.getElementById('panel-json').hidden"), true);
  await evalIn("document.getElementById('tab-json').click()");
  assert.equal(await evalIn("document.getElementById('panel-json').hidden"), false);
  assert.equal(await evalIn("document.getElementById('panel-xml').hidden"), true);
  assert.equal(await evalIn("document.getElementById('tab-json').getAttribute('aria-selected')"), 'true');
  assert.equal(await evalIn("document.getElementById('tab-xml').tabIndex"), -1);
  await evalIn("document.getElementById('tab-xml').click()");
});

await check('the filter keeps matching nodes and their ancestors', async () => {
  await evalIn(`(() => {
    const f = document.getElementById('filter');
    f.value = 'nested';
    f.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
  const paths = await evalIn(
    "Array.from(document.querySelectorAll('#tree [role=treeitem]')).map(r => r.dataset.path)"
  );
  assert.ok(paths.includes('Flat.img/nested/deep'), 'match must survive');
  assert.ok(paths.includes('Flat.img'), 'ancestor must stay so the match is reachable');
  assert.ok(!paths.includes('Flat.img/count'), 'non-match must be dropped');
});

await check('a filter with no match shows the empty note, not a blank pane', async () => {
  await evalIn(`(() => {
    const f = document.getElementById('filter');
    f.value = 'zzz_no_such_node';
    f.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
  assert.equal(await evalIn("document.getElementById('tree-empty').hidden"), false);
  await evalIn(`(() => {
    const f = document.getElementById('filter');
    f.value = '';
    f.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
});

// The regression this guards: `renderTree` runs on every `input` event, and it
// used to call `first.focus()` unconditionally. Typing one character therefore
// moved focus to the first tree row, and the SECOND character went to the tree
// instead of the input — the filter was left holding a single letter. Setting
// `.value` in JS cannot catch this: it dispatches no real keystroke, so the
// suite needs genuine key events through the input pipeline.
await check('typing more than one character keeps focus in the filter', async () => {
  await evalIn(`(() => {
    const f = document.getElementById('filter');
    f.focus();
    f.value = '';
  })()`);
  assert.equal(await evalIn("document.activeElement.id"), 'filter');
  for (const [k, code, vk] of [
    ['n', 'KeyN', 78],
    ['e', 'KeyE', 69],
    ['s', 'KeyS', 83],
  ]) {
    await call('Input.dispatchKeyEvent', { type: 'keyDown', key: k, code, text: k, unmodifiedText: k, windowsVirtualKeyCode: vk });
    await call('Input.dispatchKeyEvent', { type: 'keyUp', key: k, code, windowsVirtualKeyCode: vk });
    await new Promise((r) => setTimeout(r, 120));
  }
  assert.equal(
    await evalIn("document.getElementById('filter').value"),
    'nes',
    'every keystroke must land in the filter'
  );
  assert.equal(await evalIn("document.activeElement.id"), 'filter', 'focus must not leave the input');
  // Reset for the checks that follow.
  await evalIn(`(() => {
    const f = document.getElementById('filter');
    f.value = '';
    f.dispatchEvent(new Event('input', { bubbles: true }));
  })()`);
});

await check('switching images revokes the previous image canvas blob', async () => {
  // Object URLs are a real leak if they are never revoked: each decoded canvas
  // pins its PNG bytes for the lifetime of the document. Instrument
  // createObjectURL/revokeObjectURL and switch images with a canvas selected.
  await evalIn(`(() => {
    window.__urls = { made: [], revoked: [] };
    const make = URL.createObjectURL.bind(URL);
    const drop = URL.revokeObjectURL.bind(URL);
    URL.createObjectURL = (b) => { const u = make(b); window.__urls.made.push(u); return u; };
    URL.revokeObjectURL = (u) => { window.__urls.revoked.push(u); return drop(u); };
  })()`);
  await evalIn(`(() => {
    const r = Array.from(document.querySelectorAll('#tree [role=treeitem]'))
      .find(x => x.dataset.path === 'Flat.img/icon');
    r.click();
  })()`);
  await until("document.getElementById('canvas-img').getAttribute('src')?.startsWith('blob:')", 'canvas blob');
  const before = await evalIn("({ made: window.__urls.made.length, revoked: window.__urls.revoked.length })");
  await evalIn("document.querySelectorAll('#images button')[1].click()");
  await until("document.querySelectorAll('#images button')[1].getAttribute('aria-current') === 'true'", 'image switch');
  const after = await evalIn("({ made: window.__urls.made.length, revoked: window.__urls.revoked.length })");
  assert.ok(before.made >= 1, 'the canvas must have produced an object URL');
  assert.ok(
    after.revoked > before.revoked,
    `switching images must revoke the previous blob (revoked went ${before.revoked} -> ${after.revoked})`
  );
  assert.equal(
    await evalIn("document.getElementById('canvas-img').getAttribute('src')"),
    null,
    'the previous image canvas must not stay on screen'
  );
  // Back to Flat.img/icon so later checks see the usual state.
  await evalIn("document.querySelectorAll('#images button')[0].click()");
  await until("document.querySelectorAll('#images button')[0].getAttribute('aria-current') === 'true'", 'image switch back');
});

await check('switching images clears the stale selection', async () => {
  await evalIn("document.querySelectorAll('#images button')[1].click()");
  await until("document.querySelectorAll('#images button')[1].getAttribute('aria-current') === 'true'", 'image switch');
  const placeholder = await evalIn("document.getElementById('detail-placeholder').hidden");
  assert.equal(placeholder, false, 'detail must fall back to the placeholder');
  await evalIn("document.querySelectorAll('#images button')[0].click()");
  await until("document.querySelectorAll('#images button')[0].getAttribute('aria-current') === 'true'", 'image switch back');
});

// --- error state -----------------------------------------------------------

await check('an unreadable file shows the error state, not a blank page', async () => {
  const junk = join(profile, 'not-a-wz.bin');
  const { writeFile } = await import('node:fs/promises');
  await writeFile(junk, new Uint8Array([1, 2, 3, 4, 5, 6, 7, 8]));
  const { root } = await call('DOM.getDocument');
  const { nodeId } = await call('DOM.querySelector', { nodeId: root.nodeId, selector: '#file' });
  await call('DOM.setFileInputFiles', { nodeId, files: [junk] });
  await until("document.getElementById('error').hidden === false", 'error state');
  await onlyTheseVisible('error');
  const body = await evalIn("document.getElementById('error-body').textContent");
  assert.ok(body.length > 0, 'the error must say something');
  assert.equal(await evalIn("document.getElementById('error').getAttribute('role')"), 'alert');
  await evalIn("document.getElementById('error-dismiss').click()");
  await onlyTheseVisible('empty');
});

// --- console hygiene -------------------------------------------------------

await check('no uncaught errors or console.error during the whole run', () => {
  assert.deepEqual(consoleErrors, [], `console errors: ${consoleErrors.join(' | ')}`);
});

// ---- teardown -------------------------------------------------------------

ws.close();
child.kill();
// Chrome flushes its dictionaries on the way out, so an immediate recursive
// delete races the process teardown and throws EBUSY on Windows. Wait for the
// exit, then clean up, and treat a locked file as harmless.
await new Promise((res) => {
  if (child.exitCode !== null) return res();
  child.once('exit', res);
  setTimeout(res, 5000);
});
await rm(profile, { recursive: true, force: true }).catch(() => {});

console.log(`\n${passed} passed, ${failed} failed`);
process.exit(failed === 0 ? 0 : 1);

/**
 * Browser viewer for WZ archives.
 *
 * Serves one purpose: let someone open a `.wz` file and see what is inside it
 * without installing anything. All parsing happens in `worker.js`; this file
 * only owns DOM state and keyboard behaviour.
 *
 * State machine — exactly one of these is visible at a time, so "nothing here"
 * is never ambiguous between "no file", "failed" and "still working":
 *
 *   empty ──open──▶ loading ──▶ workspace
 *     ▲                │
 *     │                └──error──▶ empty
 *     └────────────────────────────┘
 *
 * Serve the directory over http (ES modules and `WebAssembly.instantiate`
 * streaming both refuse `file://`):
 *
 *   wasm-pack build --target web --out-dir pkg-web --out-name wz_core --release
 *   python -m http.server -d crates/wz-wasm/viewer 8080
 */

const $ = (id) => document.getElementById(id);

/** How long one worker round-trip may take before the page gives up on it.
 *  Generous, because a 200 MB archive legitimately blocks the worker for a
 *  while — but finite, because silence from a dead worker is otherwise
 *  indistinguishable from slow work. */
const TIMEOUT_MS = 30_000;

const ui = {
  meta: $('meta'),
  empty: $('empty'),
  error: $('error'),
  errorTitle: $('error-title'),
  errorBody: $('error-body'),
  loading: $('loading'),
  loadingText: $('loading-text'),
  workspace: $('workspace'),
  images: $('images'),
  tree: $('tree'),
  treeEmpty: $('tree-empty'),
  filter: $('filter'),
  detail: $('detail'),
  detailPlaceholder: $('detail-placeholder'),
  detailPath: $('detail-path'),
  detailType: $('detail-type'),
  detailValue: $('detail-value'),
  canvas: $('detail-canvas'),
  canvasImg: $('canvas-img'),
  canvasNote: $('canvas-note'),
  sound: $('detail-sound'),
  soundAudio: $('sound-audio'),
  soundNote: $('sound-note'),
  file: $('file'),
};

const state = {
  /** @type {{headerLabel?:string, version?:number, encryption:string, imageCount:number, imageNames:string[], engineVersion:string}|null} */
  meta: null,
  /** imageIndex -> node records from `flattenImage` */
  images: new Map(),
  /** current image index */
  imageIndex: -1,
  /** current selection, by node path */
  selectedPath: null,
  /** every pending request, so a late reply cannot repaint a stale view */
  pending: new Map(),
  nextId: 1,
  /** object URLs created for decoded assets, revoked when the selection changes */
  assetUrls: [],
};

let worker = null;

// ---- state machine ---------------------------------------------------

function show(name) {
  ui.empty.hidden = name !== 'empty';
  ui.loading.hidden = name !== 'loading';
  ui.error.hidden = name !== 'error';
  ui.workspace.hidden = name !== 'workspace';
}

function showError(title, body) {
  // Reveal first, then write: a live region whose text changes while it is still
  // hidden is not announced by a screen reader.
  show('error');
  ui.errorTitle.textContent = title;
  ui.errorBody.textContent = body;
}

// ---- worker plumbing -------------------------------------------------

function request(payload, transfer) {
  return new Promise((resolve, reject) => {
    const id = state.nextId++;
    // A request gets a deadline. `postMessage` into a worker that died mid-parse
    // is a silent no-op — no reply, no `error` event, no `messageerror` — so
    // without this every `await request(...)` hangs forever and the viewer sits
    // in `loading` with a spinner that never resolves. That is exactly what a
    // wasm abort inside the worker looks like from the page: the archive is
    // unopenable, yet indistinguishable from "still working".
    const timer = setTimeout(() => {
      if (!state.pending.has(id)) return;
      state.pending.delete(id);
      // Drop the worker so the next attempt starts from a clean parser.
      worker?.terminate();
      reject(new Error(`${payload.type} timed out after ${Math.round(TIMEOUT_MS / 1000)}s`));
    }, TIMEOUT_MS);
    state.pending.set(id, {
      resolve: (v) => { clearTimeout(timer); resolve(v); },
      reject: (e) => { clearTimeout(timer); reject(e); },
    });
    worker.postMessage({ ...payload, id }, transfer ?? []);
  });
}

function startWorker() {
  if (worker) worker.terminate();
  worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
  worker.onmessage = (event) => {
    const { id, type } = event.data;
    if (type === 'opened') return void onOpened(event.data);
    const entry = state.pending.get(id);
    if (!entry) return; // superseded: a newer request owns the view now
    state.pending.delete(id);
    if (type === 'error') entry.reject(new Error(event.data.message));
    else entry.resolve(event.data);
  };
  worker.onerror = (event) => {
    showError('The worker failed to start', event.message || 'Unknown worker error');
  };
}

/**
 * The wasm artefact sits in a sibling build directory. `--out-name wz_core`
 * is what puts `wz_core.js` at its base (ADR 0001), so the file name is fixed
 * here but the directory is resolved relative to this page.
 */
function moduleUrl() {
  return new URL('../pkg-web/wz_core.js', import.meta.url).href;
}

async function openFile(file) {
  if (!file) return;
  startWorker();
  show('loading');
  ui.loadingText.textContent = `Reading ${file.name}…`;
  state.meta = null;
  state.images.clear();
  state.selectedPath = null;

  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    await request({
      type: 'open',
      name: file.name,
      bytes: bytes.buffer,
      moduleUrl: moduleUrl(),
    }, [bytes.buffer]);
  } catch (e) {
    // A Rust `InvalidData`/`Unsupported` message arrives as a plain string.
    showError('Could not read that archive', `${file.name}: ${e.message}`);
  }
}

function onOpened(msg) {
  state.meta = msg.archive;
  ui.meta.replaceChildren();
  // One argument per call: a fact to show. Facts are appended as bold runs so
  // the label ("version", "encryption") stays visually subordinate to the value.
  const add = (value) => {
    if (value === undefined || value === null || value === '') return;
    const b = document.createElement('b');
    b.textContent = String(value);
    ui.meta.append(b, '  ');
  };
  add(msg.archive.headerLabel ?? 'archive');
  add(msg.archive.version === undefined ? undefined : `v${msg.archive.version}`);
  add(msg.archive.encryption);
  add(`${msg.archive.imageCount} image${msg.archive.imageCount === 1 ? '' : 's'}`);
  show('workspace');
  renderImages();
  if (msg.archive.imageCount > 0) void selectImage(0);
}

// ---- images ----------------------------------------------------------

function renderImages() {
  ui.images.replaceChildren();
  state.meta.imageNames.forEach((name, index) => {
    const li = document.createElement('li');
    const btn = document.createElement('button');
    btn.type = 'button';
    btn.textContent = name;
    btn.setAttribute('aria-current', String(index === state.imageIndex));
    btn.addEventListener('click', () => void selectImage(index));
    li.append(btn);
    ui.images.append(li);
  });
}

async function selectImage(index) {
  state.imageIndex = index;
  state.selectedPath = null;
  ui.filter.value = '';
  for (const btn of ui.images.querySelectorAll('button')) btn.setAttribute('aria-current', 'false');
  ui.images.children[index]?.firstElementChild?.setAttribute('aria-current', 'true');

  const { nodes } = await request({ type: 'image', index });
  state.images.set(index, nodes);
  renderTree(nodes);
  // Release the previous image's decoded blob *before* the new pane renders.
  // Leaving it attached shows the last canvas of the image you just left while
  // the placeholder claims nothing is selected — and the object URL is never
  // revoked, so switching images repeatedly grows wasm-side and DOM-side memory.
  releaseAssets();
  ui.detail.hidden = true;
  ui.detailPlaceholder.hidden = false;
}

// ---- tree ------------------------------------------------------------

/** Records are flat `{path, type, value, isCanvas}`; this reconstructs the
 *  hierarchy by path prefix, which is exact because paths are `/`-separated
 *  and each segment is a real node name. */
function buildHierarchy(nodes) {
  const byPath = new Map(nodes.map((n) => [n.path, n]));
  const roots = [];
  for (const node of nodes) {
    node.children = [];
    const parentPath = node.path.split('/').slice(0, -1).join('/');
    const parent = parentPath ? byPath.get(parentPath) : null;
    if (parent) parent.children.push(node);
    else roots.push(node);
  }
  return roots;
}

function renderTree(nodes) {
  const filter = ui.filter.value.trim().toLowerCase();
  ui.tree.replaceChildren();
  const roots = buildHierarchy(nodes);

  // A filter keeps matching nodes *and their ancestors*, so a matched leaf stays
  // reachable instead of being rendered with no path above it.
  const visible = new Set();
  if (filter) {
    for (const node of nodes) {
      if (!node.path.toLowerCase().includes(filter)) continue;
      visible.add(node.path);
      for (let i = node.path.length; i > 0; i = node.path.lastIndexOf('/', i - 1)) {
        visible.add(node.path.slice(0, i));
      }
    }
  }

  const kept = filter
    ? roots
        .map((n) => prune(n, (x) => visible.has(x.path)))
        .filter(Boolean)
    : roots;
  ui.treeEmpty.hidden = kept.length > 0;
  ui.tree.append(...kept.map((node) => renderItem(node, true)));
  if (kept.length) {
    // Roving tabindex still needs exactly one tabbable row.
    const first = ui.tree.querySelector('[role="treeitem"]');
    if (first) first.tabIndex = 0;
    // …but focus must only move when the user is not typing in the filter.
    // `renderTree` also runs on every `input` event, so focusing the first row
    // unconditionally yanked the caret out of the box after ONE character: the
    // second keystroke went to the tree instead of the input, and the filter was
    // left holding a single letter with no way to finish typing.
    if (first && !ui.filter.matches(':focus')) first.focus();
  }
}

/** Keep `node` only if it or a descendant passes; returns the node or null. */
function prune(node, keep) {
  const children = node.children.map((c) => prune(c, keep)).filter(Boolean);
  if (!keep(node) && children.length === 0) return null;
  node.children = children;
  return node;
}

function renderItem(node, isLastOfRoot) {
  const li = document.createElement('li');
  li.setAttribute('role', 'none');

  const row = document.createElement('div');
  row.setAttribute('role', 'treeitem');
  row.setAttribute('aria-selected', String(node.path === state.selectedPath));
  row.dataset.path = node.path;
  // Roving tabindex: every row is -1 *except* the one that owns focus, so Tab
  // reaches the tree as a single stop and the arrows move within it. Assigned
  // in `renderTree` after the tree is attached, because "first row" is only
  // knowable once filtering has decided what is visible.
  row.tabIndex = -1;

  const twisty = document.createElement('span');
  twisty.className = 'twisty';
  twisty.setAttribute('aria-hidden', 'true');
  const hasChildren = node.children.length > 0;
  twisty.textContent = hasChildren ? '▸' : '';

  const name = document.createElement('span');
  name.className = 'node-name';
  name.textContent = node.path.split('/').pop();

  const type = document.createElement('span');
  type.className = 'node-type';
  type.textContent = node.type;

  row.append(twisty, name, type);
  if (node.isCanvas) {
    const mark = document.createElement('span');
    mark.className = 'node-mark';
    mark.textContent = '◆';
    mark.title = 'canvas';
    row.append(mark);
  }
  if (node.value !== undefined) {
    const value = document.createElement('span');
    value.className = 'node-value';
    value.textContent = node.value;
    row.append(value);
  }
  row.addEventListener('click', () => void selectNode(node));
  li.append(row);

  if (hasChildren) {
    const group = document.createElement('ul');
    group.setAttribute('role', 'group');
    // Expanded by default: a viewer that hides everything behind 40 collapsed
    // rows is a worse first impression than a long list.
    row.setAttribute('aria-expanded', 'true');
    // The children go into `group`, never into `row`. Appending them to the row
    // renders them inline as siblings of the name/value spans — the tree looks
    // flat and overflows sideways, while every DOM query still finds the rows.
    group.append(...node.children.map((child) => renderItem(child, false)));
    li.append(group);
  }
  return li;
}

function allTreeItems() {
  return Array.from(ui.tree.querySelectorAll('[role="treeitem"]'));
}

/** Roving tabindex: exactly one row is tabbable at a time, and the arrow keys
 *  move the active row within the visible tree. */
function setActiveRow(row) {
  for (const item of allTreeItems()) item.tabIndex = -1;
  row.tabIndex = 0;
  row.focus();
}

ui.tree.addEventListener('keydown', (event) => {
  const items = allTreeItems();
  const current = event.target.closest('[role="treeitem"]');
  if (!current) return;
  const index = items.indexOf(current);
  let next = null;

  switch (event.key) {
    case 'ArrowDown':
      next = items[index + 1];
      break;
    case 'ArrowUp':
      next = items[index - 1];
      break;
    case 'ArrowRight': {
      const group = current.nextElementSibling;
      if (group && current.getAttribute('aria-expanded') === 'true') {
        next = group.querySelector('[role="treeitem"]');
      } else {
        // Not expanded: fall through to "move into it".
        group?.setAttribute('aria-hidden', 'false');
        current.setAttribute('aria-expanded', 'true');
        next = current.nextElementSibling?.querySelector('[role="treeitem"]');
      }
      break;
    }
    case 'ArrowLeft': {
      if (current.getAttribute('aria-expanded') === 'true' && current.nextElementSibling) {
        current.setAttribute('aria-expanded', 'false');
        break;
      }
      // Otherwise step out to the parent row.
      next = current.closest('ul[role="group"]')?.parentElement?.previousElementSibling;
      break;
    }
    case 'Home':
      next = items[0];
      break;
    case 'End':
      next = items[items.length - 1];
      break;
    case 'Enter':
    case ' ':
      event.preventDefault();
      void selectNode(current.dataset.path);
      return;
    default:
      return;
  }
  if (next) {
    event.preventDefault();
    setActiveRow(next);
  }
});

// ---- detail ----------------------------------------------------------

async function selectNode(node) {
  const target = typeof node === 'string' ? findNode(node) : node;
  if (!target) return;
  state.selectedPath = target.path;
  for (const item of allTreeItems()) {
    item.setAttribute('aria-selected', String(item.dataset.path === target.path));
  }

  ui.detailPlaceholder.hidden = true;
  ui.detail.hidden = false;
  ui.detailPath.textContent = target.path;
  ui.detailType.textContent = target.type;
  ui.detailValue.textContent = target.value ?? '—';
  ui.canvas.hidden = true;
  ui.sound.hidden = true;
  releaseAssets();

  if (target.isCanvas) {
    ui.canvas.hidden = false;
    // `path` is rooted at the image name; the bindings expect it relative.
    const nodePath = target.path.split('/').slice(1).join('/');
    ui.canvasImg.removeAttribute('src');
    try {
      const { bytes } = await request({
        type: 'asset',
        index: state.imageIndex,
        nodePath,
      });
      const url = URL.createObjectURL(new Blob([bytes], { type: 'image/png' }));
      state.assetUrls.push(url);
      ui.canvasImg.src = url;
      ui.canvasNote.textContent = 'Transparent pixels show the checkerboard.';
      // A 2x2 canvas rendered at 1:1 is two pixels — technically correct and
      // completely useless. Scale small sprites up to a legible size, and only
      // then: the CSS uses `image-rendering: pixelated`, so this invents no
      // pixels. `width`/`height` attributes rather than CSS, so the layout
      // reserves the space before the image decodes and does not jump.
      const zoomSmall = (el) => {
        // Aim for ~160px, capped at 16x. The cap matters: a 1x1 marker would
        // otherwise balloon to 160px and dominate the pane.
        const zoom = Math.min(16, Math.max(1, Math.floor(160 / Math.max(el.naturalWidth, 1))));
        if (zoom > 1) {
          el.width = el.naturalWidth * zoom;
          el.height = el.naturalHeight * zoom;
        } else {
          el.removeAttribute('width');
          el.removeAttribute('height');
        }
      };
      // `complete` is false until the bitmap is decoded, so the scale pass runs
      // on load rather than inline.
      if (ui.canvasImg.complete) zoomSmall(ui.canvasImg);
      else ui.canvasImg.addEventListener('load', () => zoomSmall(ui.canvasImg), { once: true });
    } catch (e) {
      ui.canvasNote.textContent = `Could not decode: ${e.message}`;
    }
  }

  // The XML/JSON panels cover the whole image, so refresh them for the selection.
  const [xml, json] = await Promise.all([
    request({ type: 'serialise', index: state.imageIndex, format: 'xml' }),
    request({ type: 'serialise', index: state.imageIndex, format: 'json' }),
  ]);
  $('panel-xml').textContent = xml.text;
  $('panel-json').textContent = json.text;
}

function findNode(path) {
  return (state.images.get(state.imageIndex) ?? []).find((n) => n.path === path);
}

function releaseAssets() {
  for (const url of state.assetUrls) URL.revokeObjectURL(url);
  state.assetUrls = [];
  ui.canvasImg.removeAttribute('src');
  ui.soundAudio.removeAttribute('src');
}

// ---- tabs ------------------------------------------------------------

const tabs = [$('tab-xml'), $('tab-json')];
const panels = [$('panel-xml'), $('panel-json')];
tabs.forEach((tab, i) => {
  tab.addEventListener('click', () => selectTab(i));
  tab.addEventListener('keydown', (event) => {
    const delta = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (!delta) return;
    event.preventDefault();
    selectTab((i + delta + tabs.length) % tabs.length, true);
  });
});
function selectTab(index, focus = false) {
  tabs.forEach((tab, i) => {
    tab.setAttribute('aria-selected', String(i === index));
    tab.tabIndex = i === index ? 0 : -1;
    panels[i].hidden = i !== index;
  });
  if (focus) tabs[index].focus();
}

// ---- input -----------------------------------------------------------

ui.file.addEventListener('change', () => openFile(ui.file.files[0]));
$('error-dismiss').addEventListener('click', () => show('empty'));
ui.filter.addEventListener('input', () => {
  const nodes = state.images.get(state.imageIndex);
  if (nodes) renderTree(nodes);
});

// Drag and drop anywhere, but only once a workspace exists — dropping on the
// empty state is already covered by the visible "Open archive" button.
let dragDepth = 0;
window.addEventListener('dragenter', (e) => {
  e.preventDefault();
  if (ui.workspace.hidden) return;
  dragDepth += 1;
  document.body.classList.add('dragging');
});
window.addEventListener('dragover', (e) => e.preventDefault());
window.addEventListener('dragleave', () => {
  dragDepth = Math.max(0, dragDepth - 1);
  if (dragDepth === 0) document.body.classList.remove('dragging');
});
window.addEventListener('drop', (e) => {
  e.preventDefault();
  dragDepth = 0;
  document.body.classList.remove('dragging');
  const file = e.dataTransfer?.files?.[0];
  if (file) void openFile(file);
});

show('empty');
// Jiffshot Web: the page around the wasm editor. The editor (Rust) owns the
// document and renders it; this file shows the rendered raster on a canvas
// with zoom and pan, draws the selection overlay, and wires the toolbar,
// properties panel, keyboard, clipboard and files to it.

import init, { WebEditor, registerFont } from './pkg/jiffshot_web.js';

const POINTER_DOWN = 0, POINTER_MOVE = 1, POINTER_UP = 2;
const MOD_SHIFT = 1, MOD_CTRL = 2, MOD_ALT = 4;
const FLAG_CHANGED = 1, FLAG_RESIZED = 2, FLAG_FOCUS_TEXT = 4, FLAG_COLOR_PICKED = 8;
const CURSORS = ['default', 'move', 'nwse-resize', 'nesw-resize', 'ns-resize', 'ew-resize', 'crosshair', 'pointer', 'text'];
const HANDLE_ROTATE = 12;
const HANDLE_SIZE = 9;
const BLUE = '#3d8bff';
const HIT_DISTANCE = 6; // screen pixels
const MIN_ZOOM = 0.05, MAX_ZOOM = 32;

const $ = (id) => document.getElementById(id);
const view = $('view');
const ctx = view.getContext('2d');
const stage = $('stage');

/** @type {WebEditor} */
let ed;
let docCanvas = document.createElement('canvas');
let docCtx = docCanvas.getContext('2d');
let zoom = 1;
let offset = { x: 0, y: 0 }; // where the document's top-left is, in CSS pixels
let overlay = null;
let state = null;
let drawQueued = false;
let pointerDown = null; // { id, pan, last }
let spaceHeld = false;
let lastDrawingTool = 'Arrow';

// ---- startup ---------------------------------------------------------------

async function start() {
  await init();
  await Promise.all([
    loadFont('fonts/DejaVuSans.ttf', false),
    loadFont('fonts/DejaVuSans-Bold.ttf', true),
  ]);
  ed = new WebEditor();
  buildTools();
  buildMenus();
  bindPanel();
  bindCanvas();
  bindKeys();
  bindFiles();
  $('loading').remove();
  new ResizeObserver(() => { sizeView(); requestDraw(); }).observe(stage);
  sizeView();
  reloadDisplay();
  fit();
  applyUpdate(ed.flush());
  refreshPanel();
  setStatus('Draw on the canvas, or open, paste, drop or capture an image.');
}

async function loadFont(url, bold) {
  try {
    const bytes = new Uint8Array(await (await fetch(url)).arrayBuffer());
    if (!registerFont(bold, false, bytes)) console.warn(`not a usable font: ${url}`);
  } catch (e) {
    console.warn(`could not load ${url}`, e);
  }
}

// ---- display ---------------------------------------------------------------

/** Re-reads the whole raster (open, resize). */
function reloadDisplay() {
  const w = ed.width(), h = ed.height();
  docCanvas.width = w;
  docCanvas.height = h;
  docCtx = docCanvas.getContext('2d');
  blit(0, 0, w, h);
}

/** Copies a display area from wasm to the document canvas. */
function blit(x, y, w, h) {
  const W = ed.width(), H = ed.height();
  const x0 = Math.max(0, Math.min(W, x)), y0 = Math.max(0, Math.min(H, y));
  const x1 = Math.max(x0, Math.min(W, x + w)), y1 = Math.max(y0, Math.min(H, y + h));
  if (x1 <= x0 || y1 <= y0) return;
  const px = ed.pixels(x0, y0, x1 - x0, y1 - y0);
  const data = new ImageData(new Uint8ClampedArray(px.buffer, px.byteOffset, px.length), x1 - x0, y1 - y0);
  docCtx.putImageData(data, x0, y0);
}

/** Handles an editor update: `[x, y, w, h, flags, cursor]`. */
function applyUpdate(u, pointer = false) {
  const [x, y, w, h, flags, cursor] = u;
  if (flags & FLAG_RESIZED) {
    const before = { w: docCanvas.width, h: docCanvas.height };
    reloadDisplay();
    if (before.w !== ed.width() || before.h !== ed.height()) keepVisible();
  } else if (w > 0 && h > 0) {
    blit(x, y, w, h);
  }
  overlay = JSON.parse(ed.overlay());
  if (flags & FLAG_CHANGED) refreshPanel();
  if (flags & FLAG_COLOR_PICKED) takePickedColor();
  if (flags & FLAG_FOCUS_TEXT) queueMicrotask(openTextEditor);
  if (pointer) view.style.cursor = pointerDown?.pan ? 'grabbing' : (spaceHeld ? 'grab' : CURSORS[cursor] ?? 'default');
  requestDraw();
}

/** Runs an editor command, then shows what it changed. */
function run(f) {
  try {
    const result = f();
    applyUpdate(ed.flush());
    refreshPanel();
    return result;
  } catch (e) {
    setStatus(String(e?.message ?? e), true);
    applyUpdate(ed.flush());
    return undefined;
  }
}

function sizeView() {
  const r = stage.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  view.width = Math.max(1, Math.round(r.width * dpr));
  view.height = Math.max(1, Math.round(r.height * dpr));
}

function requestDraw() {
  if (drawQueued) return;
  drawQueued = true;
  requestAnimationFrame(() => { drawQueued = false; draw(); });
}

function draw() {
  const dpr = window.devicePixelRatio || 1;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, view.width, view.height);
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  const w = docCanvas.width * zoom, h = docCanvas.height * zoom;
  ctx.save();
  ctx.shadowColor = 'rgba(0,0,0,.35)';
  ctx.shadowBlur = 18;
  ctx.shadowOffsetY = 4;
  ctx.fillStyle = '#fff';
  ctx.fillRect(offset.x, offset.y, w, h);
  ctx.restore();
  ctx.imageSmoothingEnabled = zoom < 1;
  ctx.imageSmoothingQuality = 'high';
  ctx.drawImage(docCanvas, offset.x, offset.y, w, h);
  drawOverlay();
  $('zoom-label').textContent = `${Math.round(zoom * 100)}%`;
}

const toView = (x, y) => [x * zoom + offset.x, y * zoom + offset.y];

function viewBox([x0, y0, x1, y1]) {
  const [a, b] = toView(Math.min(x0, x1), Math.min(y0, y1));
  const [c, d] = toView(Math.max(x0, x1), Math.max(y0, y1));
  return [a, b, c, d];
}

function drawOverlay() {
  if (!overlay) return;
  ctx.lineWidth = 1.2;
  for (const b of overlay.others) {
    const [x0, y0, x1, y1] = viewBox(b);
    dashed([4, 3], BLUE, () => ctx.strokeRect(x0 - 1, y0 - 1, x1 - x0 + 2, y1 - y0 + 2));
  }
  if (overlay.marquee) {
    const [x0, y0, x1, y1] = viewBox(overlay.marquee);
    if (overlay.boxSelect) {
      ctx.fillStyle = 'rgba(61,139,255,.13)';
      ctx.fillRect(x0, y0, x1 - x0, y1 - y0);
      dashed([4, 3], BLUE, () => ctx.strokeRect(x0, y0, x1 - x0, y1 - y0));
    } else {
      // Shade what a crop would remove.
      const [ix0, iy0, ix1, iy1] = viewBox([0, 0, docCanvas.width, docCanvas.height]);
      ctx.save();
      ctx.beginPath();
      ctx.rect(ix0, iy0, ix1 - ix0, iy1 - iy0);
      ctx.rect(Math.max(x0, ix0), Math.max(y0, iy0), Math.min(x1, ix1) - Math.max(x0, ix0), Math.min(y1, iy1) - Math.max(y0, iy0));
      ctx.fillStyle = 'rgba(0,0,0,.44)';
      ctx.fill('evenodd');
      ctx.restore();
      ctx.lineWidth = 1.5;
      dashed([5, 4], '#fff', () => ctx.strokeRect(x0, y0, x1 - x0, y1 - y0));
      const m = overlay.marquee;
      sizeLabel(`${Math.round(Math.abs(m[2] - m[0]))} × ${Math.round(Math.abs(m[3] - m[1]))}`, x0, y0);
    }
  }
  if (overlay.canvasHandles) {
    for (const [, x, y] of overlay.handles) {
      const [vx, vy] = toView(x, y);
      ctx.fillStyle = '#c8ccd2';
      ctx.strokeStyle = BLUE;
      ctx.lineWidth = 1.5;
      ctx.fillRect(vx - 4, vy - 4, 8, 8);
      ctx.strokeRect(vx - 4, vy - 4, 8, 8);
    }
  }
  if (overlay.selection) {
    const [x0, y0, x1, y1] = viewBox(overlay.selection);
    const cx = (x0 + x1) / 2, cy = (y0 + y1) / 2;
    ctx.save();
    ctx.translate(cx, cy);
    ctx.rotate(overlay.rotation * Math.PI / 180);
    ctx.lineWidth = 1.2;
    dashed([4, 3], BLUE, () => ctx.strokeRect(x0 - cx - 1, y0 - cy - 1, x1 - x0 + 2, y1 - y0 + 2));
    ctx.restore();
    ctx.lineWidth = 1.5;
    for (const [id, x, y] of overlay.handles) {
      const [vx, vy] = toView(x, y);
      ctx.beginPath();
      if (id === HANDLE_ROTATE) ctx.arc(vx, vy, HANDLE_SIZE / 2 + 1, 0, Math.PI * 2);
      else if (id >= 8) ctx.arc(vx, vy, HANDLE_SIZE / 2, 0, Math.PI * 2);
      else ctx.rect(vx - HANDLE_SIZE / 2, vy - HANDLE_SIZE / 2, HANDLE_SIZE, HANDLE_SIZE);
      ctx.fillStyle = '#fff';
      ctx.fill();
      ctx.strokeStyle = BLUE;
      ctx.stroke();
    }
  }
}

function dashed(pattern, color, f) {
  ctx.save();
  ctx.setLineDash(pattern);
  ctx.strokeStyle = color;
  f();
  ctx.restore();
}

function sizeLabel(text, x, y) {
  ctx.save();
  ctx.font = '12px system-ui, sans-serif';
  const w = ctx.measureText(text).width + 12;
  const top = y - 24 < 2 ? y + 4 : y - 24;
  ctx.fillStyle = 'rgba(20,22,27,.85)';
  ctx.beginPath();
  ctx.roundRect(x, top, w, 20, 4);
  ctx.fill();
  ctx.fillStyle = '#fff';
  ctx.textBaseline = 'middle';
  ctx.fillText(text, x + 6, top + 10);
  ctx.restore();
}

// ---- zoom and pan ------------------------------------------------------------

function stageSize() {
  const r = stage.getBoundingClientRect();
  return { w: r.width, h: r.height };
}

function fit() {
  const { w, h } = stageSize();
  const W = ed.width(), H = ed.height();
  zoom = Math.min(1, (w - 48) / W, (h - 48) / H);
  zoom = Math.max(MIN_ZOOM, zoom);
  offset = { x: Math.round((w - W * zoom) / 2), y: Math.round((h - H * zoom) / 2) };
  updateTextEditorPosition();
  requestDraw();
}

function zoomAround(anchorX, anchorY, next) {
  next = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, next));
  const dx = (anchorX - offset.x) / zoom, dy = (anchorY - offset.y) / zoom;
  zoom = next;
  offset = { x: anchorX - dx * zoom, y: anchorY - dy * zoom };
  updateTextEditorPosition();
  requestDraw();
}

function zoomStep(dir) {
  const steps = [0.05, 0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1, 1.5, 2, 3, 4, 6, 8, 12, 16, 24, 32];
  const next = dir > 0 ? steps.find((s) => s > zoom + 1e-6) ?? MAX_ZOOM : [...steps].reverse().find((s) => s < zoom - 1e-6) ?? MIN_ZOOM;
  const { w, h } = stageSize();
  zoomAround(w / 2, h / 2, next);
}

/** After the canvas changes size, keeps it centered when it fits. */
function keepVisible() {
  const { w, h } = stageSize();
  const W = ed.width() * zoom, H = ed.height() * zoom;
  if (W + 48 > w || H + 48 > h) fit();
  else offset = { x: Math.round((w - W) / 2), y: Math.round((h - H) / 2) };
}

// ---- pointer input -------------------------------------------------------

function modifierBits(e) {
  return (e.shiftKey ? MOD_SHIFT : 0) | (e.ctrlKey || e.metaKey ? MOD_CTRL : 0) | (e.altKey ? MOD_ALT : 0);
}

function docPoint(e) {
  const r = view.getBoundingClientRect();
  return [(e.clientX - r.left - offset.x) / zoom, (e.clientY - r.top - offset.y) / zoom];
}

function bindCanvas() {
  view.addEventListener('pointerdown', (e) => {
    if (pointerDown) return;
    closeMenu();
    if (!$('text-editor').hidden) closeTextEditor();
    view.setPointerCapture(e.pointerId);
    const pan = e.button === 1 || (e.button === 0 && spaceHeld);
    if (!pan && e.button !== 0) return;
    pointerDown = { id: e.pointerId, pan, last: [e.clientX, e.clientY] };
    if (pan) {
      view.style.cursor = 'grabbing';
      e.preventDefault();
      return;
    }
    const [x, y] = docPoint(e);
    applyUpdate(ed.pointer(POINTER_DOWN, x, y, modifierBits(e), HIT_DISTANCE / zoom), true);
  });

  view.addEventListener('pointermove', (e) => {
    const [x, y] = docPoint(e);
    showPosition(x, y);
    if (pointerDown?.pan) {
      offset.x += e.clientX - pointerDown.last[0];
      offset.y += e.clientY - pointerDown.last[1];
      pointerDown.last = [e.clientX, e.clientY];
      requestDraw();
      return;
    }
    if (pointerDown) {
      // Coalesced events keep freehand strokes smooth at low frame rates.
      const events = e.getCoalescedEvents?.() ?? [e];
      let update;
      for (const ce of events.length ? events : [e]) {
        const [cx, cy] = docPoint(ce);
        const u = ed.pointer(POINTER_MOVE, cx, cy, modifierBits(e), HIT_DISTANCE / zoom);
        update = mergeUpdate(update, u);
      }
      applyUpdate(update, true);
    } else {
      view.style.cursor = spaceHeld ? 'grab' : CURSORS[ed.hover(x, y, HIT_DISTANCE / zoom)] ?? 'default';
    }
  });

  const release = (e) => {
    if (!pointerDown || pointerDown.id !== e.pointerId) return;
    const wasPan = pointerDown.pan;
    pointerDown = null;
    if (wasPan) {
      view.style.cursor = spaceHeld ? 'grab' : 'default';
      return;
    }
    const [x, y] = docPoint(e);
    applyUpdate(ed.pointer(POINTER_UP, x, y, modifierBits(e), HIT_DISTANCE / zoom), true);
    refreshPanel();
  };
  view.addEventListener('pointerup', release);
  view.addEventListener('pointercancel', release);
  view.addEventListener('dblclick', () => {
    if (state?.selection && state.selection.text !== null) openTextEditor();
  });
  view.addEventListener('pointerleave', () => { $('pos').textContent = ''; });

  view.addEventListener('wheel', (e) => {
    e.preventDefault();
    const r = view.getBoundingClientRect();
    if (e.ctrlKey || e.metaKey) {
      zoomAround(e.clientX - r.left, e.clientY - r.top, zoom * Math.exp(-e.deltaY * 0.0025));
    } else {
      offset.x -= e.shiftKey ? e.deltaY : e.deltaX;
      offset.y -= e.shiftKey ? 0 : e.deltaY;
      updateTextEditorPosition();
      requestDraw();
    }
  }, { passive: false });
}

function mergeUpdate(a, b) {
  if (!a) return b;
  const [ax, ay, aw, ah, af] = a, [bx, by, bw, bh, bf, bc] = b;
  let x = bx, y = by, w = bw, h = bh;
  if (aw > 0 && ah > 0) {
    if (bw > 0 && bh > 0) {
      x = Math.min(ax, bx); y = Math.min(ay, by);
      w = Math.max(ax + aw, bx + bw) - x; h = Math.max(ay + ah, by + bh) - y;
    } else {
      x = ax; y = ay; w = aw; h = ah;
    }
  }
  return [x, y, w, h, af | bf, bc];
}

function showPosition(x, y) {
  const inside = x >= 0 && y >= 0 && x < ed.width() && y < ed.height();
  $('pos').textContent = inside ? `${Math.floor(x)}, ${Math.floor(y)} px` : '';
}

// ---- tools -----------------------------------------------------------------

const ICONS = {
  'Select': '<path d="M4.5 3l10 6.2-4.6 1.2L8 15z" fill="currentColor" stroke="none"/><path d="M3 3h2M3 3v2M17 17h-2M17 17v-2M17 3h-2M17 3v2M3 17h2M3 17v-2"/>',
  'Move': '<path d="M10 2.5v15M2.5 10h15M10 2.5L8 4.5M10 2.5l2 2M10 17.5l-2-2M10 17.5l2-2M2.5 10l2-2M2.5 10l2 2M17.5 10l-2-2M17.5 10l-2 2"/>',
  'Arrow': '<path d="M4 16L15.5 4.5M8.5 4.5h7v7"/>',
  'Line': '<path d="M4 16L16 4"/>',
  'Shape': '<rect x="3.5" y="5" width="13" height="10" rx="1.5"/>',
  'Text': '<path d="M5 5h10M10 5v11M7.5 16h5"/>',
  'Callout': '<path d="M3.5 4.5h13v9h-7l-4 3v-3h-2z"/>',
  'Step': '<circle cx="10" cy="10" r="7"/><path d="M8.8 7.4l1.6-1v7.2"/>',
  'Pen': '<path d="M4 16l1-4 8.5-8.5 3 3L8 15z"/>',
  'Highlight': '<path d="M6 13l1.5-5L13 2.5l4 4L11.5 12zM6 13l-2.5 2.5M3 18h9"/>',
  'Blur': '<path d="M10 3c3 4 5 6.5 5 9a5 5 0 01-10 0c0-2.5 2-5 5-9z"/>',
  'Magnify': '<circle cx="8.5" cy="8.5" r="5"/><path d="M12.3 12.3L17 17M6.5 8.5h4M8.5 6.5v4"/>',
  'Spotlight': '<circle cx="10" cy="10" r="3.5"/><path d="M10 2v2M10 16v2M2 10h2M16 10h2M4.3 4.3l1.4 1.4M14.3 14.3l1.4 1.4M4.3 15.7l1.4-1.4M14.3 5.7l1.4-1.4"/>',
  'Stamp': '<path d="M10 2.5l2.3 4.9 5.2.6-3.9 3.6 1.1 5.2L10 14.2l-4.7 2.6 1.1-5.2-3.9-3.6 5.2-.6z"/>',
  'Fill': '<path d="M3.5 9.5l6-6 6 6-6 6zM3.5 9.5h12M16.5 13c0 1.5 1 2.4 1 3.4a1 1 0 01-2 0c0-1 1-1.9 1-3.4z"/>',
  'Crop': '<path d="M6 2v12h12M2 6h12v12"/>',
  'Cut Out': '<circle cx="5.5" cy="14.5" r="2.5"/><circle cx="14.5" cy="14.5" r="2.5"/><path d="M7.3 12.7L15 3M12.7 12.7L5 3"/>',
  'Selection': '<rect x="3.5" y="4.5" width="13" height="11" stroke-dasharray="2.5 2"/>',
  'Magic Wand': '<path d="M3 17l9-9M13 2.5v2.5M17.5 7H15M16 4l-1.6 1.6M10.5 6l3.5 3.5"/>',
  'Eraser': '<path d="M8 17h9M3.5 12.5l7-7 5 5-5 5h-3z"/>',
  'Eyedropper': '<path d="M13.5 3.5l3 3-2 2-3-3zM11.5 5.5l3 3-7 7H4.5v-3z"/>',
};

const TOOL_HINTS = {
  'Select': 'Drag to select part of the image, then move it. Click an annotation to select it.',
  'Move': 'Click annotations to select and move them; Shift-drag to select several.',
  'Arrow': 'Drag to draw an arrow. Shift snaps the angle.',
  'Line': 'Drag to draw a line. Shift snaps the angle.',
  'Shape': 'Drag to draw a shape. Shift keeps it square. Polygon: click corners, Enter to finish.',
  'Text': 'Click or drag to add a text box, then type.',
  'Callout': 'Drag to add a callout bubble, then type.',
  'Step': 'Click to place numbered steps.',
  'Pen': 'Draw freehand.',
  'Highlight': 'Drag over what to highlight.',
  'Blur': 'Drag over what to hide: blur, pixelate or redact.',
  'Magnify': 'Drag to add a magnifier.',
  'Spotlight': 'Drag to spotlight an area; the rest dims.',
  'Stamp': 'Click to place a stamp.',
  'Fill': 'Click an area to fill it with the fill color.',
  'Crop': 'Drag the area to keep.',
  'Cut Out': 'Drag the strip to remove; the rest closes the gap.',
  'Selection': 'Select part of the image to move or delete it.',
  'Magic Wand': 'Click to select similar colors.',
  'Eraser': 'Drag to erase annotations and image pixels.',
  'Eyedropper': 'Click to pick a color for the previous tool.',
};

const DRAWING = new Set(['Arrow', 'Line', 'Shape', 'Text', 'Callout', 'Step', 'Pen', 'Highlight', 'Blur', 'Magnify', 'Spotlight', 'Stamp', 'Fill']);

function buildTools() {
  const nav = $('tools');
  const groups = [['Select', 'Move'], ['Arrow', 'Line', 'Shape', 'Text', 'Callout', 'Step', 'Pen', 'Highlight'],
    ['Blur', 'Magnify', 'Spotlight', 'Stamp', 'Fill'], ['Crop', 'Cut Out', 'Selection', 'Magic Wand', 'Eraser', 'Eyedropper']];
  const available = new Set(JSON.parse(ed.tools()));
  groups.forEach((group, i) => {
    if (i) nav.append(document.createElement('hr'));
    for (const name of group) {
      if (!available.has(name)) continue;
      const b = document.createElement('button');
      b.dataset.tool = name;
      b.title = name;
      b.innerHTML = `<svg viewBox="0 0 20 20">${ICONS[name] ?? ''}</svg>`;
      b.addEventListener('click', () => selectTool(name));
      nav.append(b);
    }
  });
}

function selectTool(name) {
  closeTextEditor();
  if (DRAWING.has(name)) lastDrawingTool = name;
  run(() => ed.setTool(name));
}

function takePickedColor() {
  const color = ed.pickedColor();
  if (!color) return;
  const tool = lastDrawingTool;
  ed.setTool(tool);
  ed.setStyle(tool === 'Text' ? 'textColor' : (tool === 'Fill' ? 'fill' : 'stroke'), color);
  setStatus(`Picked ${color} for ${tool}.`);
  queueMicrotask(() => { applyUpdate(ed.flush()); refreshPanel(); });
}

// ---- properties panel ------------------------------------------------------

const CAPS = ['None', 'Arrow', 'Open arrow', 'Dot', 'Square', 'Diamond', 'Taper'];
const AMOUNTS = {
  Blur: { label: 'Strength', min: 1, max: 40, step: 1 },
  Magnify: { label: 'Zoom', min: 1.25, max: 6, step: 0.25 },
  Spotlight: { label: 'Dim', min: 0.1, max: 0.95, step: 0.05 },
  'Magic Wand': { label: 'Tolerance', min: 1, max: 100, step: 1 },
  Fill: { label: 'Tolerance', min: 0, max: 100, step: 1 },
  Pen: { label: 'Smooth', min: 0, max: 10, step: 1 },
};

/** Which panel rows each tool shows. */
function relevant(tool, s) {
  const text = ['Text', 'Callout', 'Step'].includes(tool) || (s.selection && s.selection.text !== null);
  const vector = ['Arrow', 'Line', 'Shape', 'Callout', 'Pen', 'Highlight', 'Magnify'].includes(tool);
  return {
    variant: s.variants.length > 0,
    amount: s.hasAmount,
    stroke: vector || tool === 'Step' || (tool === 'Select' || tool === 'Move') && s.selection,
    fill: ['Shape', 'Callout', 'Step', 'Highlight', 'Fill', 'Blur', 'Text'].includes(tool) || (tool === 'Select' || tool === 'Move') && s.selection,
    width: vector || tool === 'Eraser' || ((tool === 'Select' || tool === 'Move') && s.selection),
    caps: ['Arrow', 'Line'].includes(tool),
    dash: ['Arrow', 'Line', 'Shape'].includes(tool),
    text,
    opacity: DRAWING.has(tool) || ((tool === 'Select' || tool === 'Move') && s.selection),
    shadow: DRAWING.has(tool) || ((tool === 'Select' || tool === 'Move') && s.selection),
    selection: !!s.selection || s.selectedCount > 0,
    'selected-text': !!(s.selection && s.selection.text !== null),
  };
}

function bindPanel() {
  for (const sel of document.querySelectorAll('select[data-caps]')) {
    sel.innerHTML = CAPS.map((c) => `<option>${c}</option>`).join('');
  }
  $('variant').addEventListener('change', (e) => run(() => ed.setVariant(e.target.value)));
  $('amount').addEventListener('input', (e) => {
    $('amount-out').textContent = e.target.value;
    run(() => ed.setAmount(parseFloat(e.target.value)));
  });
  const color = (id, prop, toggle) => {
    const input = $(id);
    const send = () => {
      const alpha = toggle && !$(toggle).checked ? 0 : (state?.style[`${prop}Alpha`] || 255);
      const hex = input.value.slice(1);
      run(() => ed.setStyle(prop, `#${alpha.toString(16).padStart(2, '0')}${hex}`));
    };
    input.addEventListener('input', () => { if (toggle) $(toggle).checked = true; send(); });
    input.addEventListener('change', () => ed.seal());
    if (toggle) $(toggle).addEventListener('change', () => { send(); ed.seal(); });
  };
  color('stroke', 'stroke', 'stroke-on');
  color('fill', 'fill', 'fill-on');
  $('text-color').addEventListener('input', (e) => run(() => ed.setStyle('textColor', e.target.value)));
  const range = (id, prop, out, scale = 1) => {
    $(id).addEventListener('input', (e) => {
      if (out) $(out).textContent = e.target.value;
      run(() => ed.setStyle(prop, String(parseFloat(e.target.value) / scale)));
    });
    $(id).addEventListener('change', () => ed.seal());
  };
  range('width', 'width', 'width-out');
  range('opacity', 'opacity', 'opacity-out', 100);
  range('font-size', 'fontSize');
  for (const [id, prop] of [['bold', 'bold'], ['italic', 'italic'], ['shadow', 'shadow']]) {
    $(id).addEventListener('change', (e) => { run(() => ed.setStyle(prop, String(e.target.checked))); ed.seal(); });
  }
  for (const [id, prop] of [['dash', 'dash'], ['start-cap', 'startCap'], ['end-cap', 'endCap']]) {
    $(id).addEventListener('change', (e) => { run(() => ed.setStyle(prop, e.target.value)); ed.seal(); });
  }
}

function refreshPanel() {
  state = JSON.parse(ed.state());
  const s = state, st = s.style;
  const tool = s.tool;
  document.querySelectorAll('#tools button').forEach((b) => b.classList.toggle('active', b.dataset.tool === tool));
  $('panel-title').textContent = s.selection ? `${tool} · selected` : tool;
  const show = relevant(tool, s);
  document.querySelectorAll('[data-show]').forEach((el) => { el.hidden = !show[el.dataset.show]; });

  const variant = $('variant');
  const options = s.variants.join('\u0000');
  if (variant.dataset.options !== options) {
    variant.innerHTML = s.variants.map((v) => `<option>${escapeHtml(v)}</option>`).join('');
    variant.dataset.options = options;
  }
  setValue(variant, s.variant);

  const amount = AMOUNTS[tool] ?? (s.hasAmount ? { label: 'Amount', min: 0, max: 40, step: 1 } : null);
  if (amount) {
    const a = $('amount');
    a.min = amount.min; a.max = amount.max; a.step = amount.step;
    $('amount-label').textContent = amount.label;
    setValue(a, s.amount);
    $('amount-out').textContent = +(+s.amount).toFixed(2);
  }
  setValue($('stroke'), st.stroke);
  $('stroke-on').checked = st.strokeAlpha > 0;
  setValue($('fill'), st.fill);
  $('fill-on').checked = st.fillAlpha > 0;
  setValue($('text-color'), st.textColor);
  setValue($('width'), Math.round(st.width));
  $('width-out').textContent = Math.round(st.width);
  setValue($('opacity'), Math.round(st.opacity * 100));
  $('opacity-out').textContent = `${Math.round(st.opacity * 100)}`;
  setValue($('font-size'), Math.round(st.fontSize));
  $('bold').checked = st.bold;
  $('italic').checked = st.italic;
  $('shadow').checked = st.shadow;
  setValue($('dash'), st.dash);
  setValue($('start-cap'), st.startCap);
  setValue($('end-cap'), st.endCap);

  $('hint').textContent = TOOL_HINTS[tool] ?? '';
  $('doc-size').textContent = `${s.width} × ${s.height}`;
  $('doc-objects').textContent = s.objects;
  const undo = document.querySelector('[data-cmd=undo]'), redo = document.querySelector('[data-cmd=redo]');
  undo.disabled = !s.undo;
  undo.title = s.undo ? `Undo ${s.undo} (Ctrl+Z)` : 'Undo (Ctrl+Z)';
  redo.disabled = !s.redo;
  redo.title = s.redo ? `Redo ${s.redo} (Ctrl+Y)` : 'Redo (Ctrl+Y)';
  document.title = `${s.modified ? '• ' : ''}Jiffshot Web`;
}

/** Sets a control's value unless the user is editing it. */
function setValue(el, value) {
  if (document.activeElement === el && el.type !== 'checkbox') return;
  if (el.value !== String(value)) el.value = value;
}

function escapeHtml(s) {
  return s.replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
}

// ---- text editing ----------------------------------------------------------

function openTextEditor() {
  const s = JSON.parse(ed.state());
  if (!s.selection || s.selection.text === null) return;
  const box = $('text-editor');
  box.value = s.selection.text ?? '';
  box.hidden = false;
  updateTextEditorPosition();
  box.focus();
  box.select();
}

function updateTextEditorPosition() {
  const box = $('text-editor');
  if (box.hidden || !overlay?.selection) return;
  const [x0, , , y1] = viewBox(overlay.selection);
  const { w, h } = stageSize();
  box.style.left = `${Math.max(8, Math.min(w - 220, x0))}px`;
  box.style.top = `${Math.max(8, Math.min(h - 80, y1 + 10))}px`;
}

function closeTextEditor() {
  const box = $('text-editor');
  if (box.hidden) return;
  box.hidden = true;
  ed.seal();
  view.focus?.();
}

function bindTextEditor() {
  const box = $('text-editor');
  box.addEventListener('input', () => {
    ed.setSelectedText(box.value);
    applyUpdate(ed.flush());
    updateTextEditorPosition();
  });
  box.addEventListener('keydown', (e) => {
    e.stopPropagation();
    if (e.key === 'Escape' || (e.key === 'Enter' && (e.ctrlKey || e.metaKey))) {
      e.preventDefault();
      closeTextEditor();
    }
  });
  box.addEventListener('blur', () => setTimeout(closeTextEditor, 0));
}

// ---- keyboard --------------------------------------------------------------

function typing(e) {
  const t = e.target;
  return t instanceof HTMLTextAreaElement || (t instanceof HTMLInputElement && !['checkbox', 'range', 'color'].includes(t.type)) || t instanceof HTMLSelectElement;
}

function bindKeys() {
  bindTextEditor();
  window.addEventListener('keydown', (e) => {
    if (e.key === ' ' && !typing(e)) {
      if (!spaceHeld) { spaceHeld = true; if (!pointerDown) view.style.cursor = 'grab'; }
      e.preventDefault();
      return;
    }
    if (typing(e)) return;
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    const handled = (() => {
      if (mod && k === 'z' && !e.shiftKey) return command('undo');
      if (mod && (k === 'y' || (k === 'z' && e.shiftKey))) return command('redo');
      if (mod && k === 'a') return run(() => ed.selectAll()), true;
      if (mod && k === 'd') return command('duplicate');
      if (mod && k === 'o') return command('open');
      if (mod && k === 's') return save('jsd'), true;
      if (mod && k === 'c') return command('copy');
      if (mod && (k === '=' || k === '+')) return command('zoom-in');
      if (mod && k === '-') return command('zoom-out');
      if (mod && k === '0') return command('fit');
      if (mod && k === '1') { const { w, h } = stageSize(); zoomAround(w / 2, h / 2, 1); return true; }
      if (mod) return false;
      if (k === 'delete' || k === 'backspace') return command('delete');
      if (k === 'escape') { closeMenu(); return run(() => ed.deselect()), true; }
      if (k === 'enter') return run(() => ed.finishPolygon()), true;
      const step = e.shiftKey ? 10 : 1;
      const arrows = { arrowleft: [-step, 0], arrowright: [step, 0], arrowup: [0, -step], arrowdown: [0, step] };
      if (arrows[k]) return run(() => ed.nudge(...arrows[k])), true;
      return false;
    })();
    if (handled) e.preventDefault();
  });
  window.addEventListener('keyup', (e) => {
    if (e.key === ' ') { spaceHeld = false; if (!pointerDown) view.style.cursor = 'default'; }
  });
  window.addEventListener('blur', () => { spaceHeld = false; });
}

// ---- commands and menus ----------------------------------------------------

function command(name) {
  switch (name) {
    case 'new': {
      if (!confirmDiscard()) return true;
      const input = prompt('Canvas size (width × height)', '1280 x 800');
      if (!input) return true;
      const [w, h] = input.split(/[^0-9]+/).filter(Boolean).map(Number);
      if (!(w > 0 && h > 0)) { setStatus('Enter a size like 1280 x 800.', true); return true; }
      run(() => ed.newBlank(w, h));
      reloadDisplay();
      fit();
      return true;
    }
    case 'open': if (confirmDiscard()) $('file-open').click(); return true;
    case 'insert': $('file-insert').click(); return true;
    case 'capture': capture(); return true;
    case 'undo': run(() => ed.undo()); return true;
    case 'redo': run(() => ed.redo()); return true;
    case 'delete': run(() => ed.deleteSelected()); return true;
    case 'duplicate': run(() => ed.duplicateSelected()); return true;
    case 'front': run(() => ed.arrange(2)); return true;
    case 'back': run(() => ed.arrange(-2)); return true;
    case 'edit-text': openTextEditor(); return true;
    case 'zoom-in': zoomStep(1); return true;
    case 'zoom-out': zoomStep(-1); return true;
    case 'fit': fit(); return true;
    case 'copy': copyImage(); return true;
    default: return false;
  }
}

function buildMenus() {
  document.querySelectorAll('[data-cmd]').forEach((b) => b.addEventListener('click', () => command(b.dataset.cmd)));
  const effects = JSON.parse(ed.effectNames());
  const menus = {
    image: [
      ['Rotate left', () => run(() => ed.rotate(false))],
      ['Rotate right', () => run(() => ed.rotate(true))],
      ['Flip horizontal', () => run(() => ed.flip(true))],
      ['Flip vertical', () => run(() => ed.flip(false))],
      null,
      ['Expand canvas to fit', () => run(() => ed.expandToFit())],
      ['Flatten annotations', () => run(() => ed.flatten())],
    ],
    effects: effects.map((name) => [name, () => { run(() => ed.applyEffect(name)); setStatus(`${name} applied. Ctrl+Z undoes it.`); }]),
    save: [
      ['PNG image', () => save('png')],
      ['JPEG image', () => save('jpeg')],
      ['WebP image', () => save('webp')],
      ['PDF', () => save('pdf')],
      null,
      ['Jiffshot document (.jsd)', () => save('jsd')],
    ],
  };
  document.querySelectorAll('[data-menu]').forEach((b) => b.addEventListener('click', (e) => {
    e.stopPropagation();
    const menu = $('menu');
    if (!menu.hidden && menu.dataset.owner === b.dataset.menu) { closeMenu(); return; }
    openMenu(b, menus[b.dataset.menu]);
  }));
  document.addEventListener('click', closeMenu);
}

function openMenu(anchor, items) {
  const menu = $('menu');
  menu.innerHTML = '';
  menu.dataset.owner = anchor.dataset.menu;
  for (const item of items) {
    if (!item) { menu.append(document.createElement('hr')); continue; }
    const b = document.createElement('button');
    b.textContent = item[0];
    b.addEventListener('click', () => { closeMenu(); item[1](); });
    menu.append(b);
  }
  menu.hidden = false;
  const r = anchor.getBoundingClientRect();
  const left = Math.min(r.left, window.innerWidth - menu.offsetWidth - 8);
  menu.style.left = `${Math.max(8, left)}px`;
  menu.style.top = `${r.bottom + 4}px`;
}

function closeMenu() {
  $('menu').hidden = true;
}

// ---- files, clipboard and capture ----------------------------------------

function confirmDiscard() {
  return !ed.isModified() || confirm('Discard the changes to this image?');
}

async function openFile(file) {
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    closeTextEditor();
    ed.open(bytes);
    reloadDisplay();
    fit();
    applyUpdate(ed.flush());
    refreshPanel();
    setStatus(`Opened ${file.name} (${ed.width()} × ${ed.height()}).`);
  } catch (e) {
    setStatus(`Could not open ${file.name}: ${e?.message ?? e}`, true);
  }
}

async function insertFile(file) {
  try {
    const bytes = new Uint8Array(await file.arrayBuffer());
    run(() => ed.pasteImage(bytes));
    setStatus(`Inserted ${file.name || 'image'}.`);
  } catch (e) {
    setStatus(`Could not insert the image: ${e?.message ?? e}`, true);
  }
}

function bindFiles() {
  $('file-open').addEventListener('change', (e) => {
    const f = e.target.files?.[0];
    if (f) openFile(f);
    e.target.value = '';
  });
  $('file-insert').addEventListener('change', (e) => {
    const f = e.target.files?.[0];
    if (f) insertFile(f);
    e.target.value = '';
  });
  let depth = 0;
  const drop = $('drop');
  window.addEventListener('dragenter', (e) => {
    if (![...(e.dataTransfer?.types ?? [])].includes('Files')) return;
    depth++;
    drop.hidden = false;
  });
  window.addEventListener('dragleave', () => { if (--depth <= 0) { depth = 0; drop.hidden = true; } });
  window.addEventListener('dragover', (e) => e.preventDefault());
  window.addEventListener('drop', (e) => {
    e.preventDefault();
    depth = 0;
    drop.hidden = true;
    const f = e.dataTransfer?.files?.[0];
    if (!f) return;
    // Shift-drop, or dropping onto an edited image, adds it as an object.
    if (e.shiftKey || (ed.isModified() && !f.name.toLowerCase().endsWith('.jsd'))) insertFile(f);
    else openFile(f);
  });
  window.addEventListener('paste', (e) => {
    if (typing(e)) return;
    const item = [...(e.clipboardData?.items ?? [])].find((i) => i.type.startsWith('image/'));
    if (!item) return;
    e.preventDefault();
    insertFile(item.getAsFile());
  });
  window.addEventListener('beforeunload', (e) => {
    if (ed?.isModified()) { e.preventDefault(); e.returnValue = ''; }
  });
}

const MIME = { png: 'image/png', jpeg: 'image/jpeg', webp: 'image/webp', pdf: 'application/pdf', jsd: 'application/zip' };

function save(format) {
  try {
    const bytes = format === 'jsd' ? ed.saveDocument() : ed.export(format, 90);
    const ext = format === 'jpeg' ? 'jpg' : format;
    const stamp = new Date().toISOString().replace(/[-:]/g, '').replace('T', '-').slice(0, 15);
    download(new Blob([bytes], { type: MIME[format] }), `jiffshot-${stamp}.${ext}`);
    refreshPanel();
    setStatus(`Saved ${format.toUpperCase()} (${formatBytes(bytes.length)}).`);
  } catch (e) {
    setStatus(`Could not save: ${e?.message ?? e}`, true);
  }
}

function download(blob, name) {
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = name;
  document.body.append(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

async function copyImage() {
  try {
    const png = ed.export('png', 90);
    await navigator.clipboard.write([new ClipboardItem({ 'image/png': new Blob([png], { type: 'image/png' }) })]);
    setStatus('Image copied to the clipboard.');
  } catch (e) {
    setStatus(`Could not copy: ${e?.message ?? e}`, true);
  }
}

async function capture() {
  if (!navigator.mediaDevices?.getDisplayMedia) {
    setStatus('This browser cannot capture the screen.', true);
    return;
  }
  if (!confirmDiscard()) return;
  let stream;
  try {
    stream = await navigator.mediaDevices.getDisplayMedia({ video: { cursor: 'never' }, audio: false });
    const video = document.createElement('video');
    video.muted = true;
    video.srcObject = stream;
    await video.play();
    // Let the first real frame arrive; some browsers start with a blank one.
    await new Promise((r) => (video.requestVideoFrameCallback ? video.requestVideoFrameCallback(() => r()) : setTimeout(r, 300)));
    await new Promise((r) => setTimeout(r, 150));
    const c = document.createElement('canvas');
    c.width = video.videoWidth;
    c.height = video.videoHeight;
    const cctx = c.getContext('2d');
    cctx.drawImage(video, 0, 0);
    const data = cctx.getImageData(0, 0, c.width, c.height);
    closeTextEditor();
    ed.openRgba(c.width, c.height, new Uint8Array(data.data.buffer));
    reloadDisplay();
    fit();
    applyUpdate(ed.flush());
    refreshPanel();
    setStatus(`Captured ${c.width} × ${c.height}. Crop it with the Crop tool.`);
  } catch (e) {
    if (e?.name !== 'NotAllowedError') setStatus(`Capture failed: ${e?.message ?? e}`, true);
  } finally {
    stream?.getTracks().forEach((t) => t.stop());
  }
}

function formatBytes(n) {
  return n < 1024 * 1024 ? `${Math.max(1, Math.round(n / 1024))} KB` : `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function setStatus(text, error = false) {
  const el = $('status');
  el.textContent = text;
  el.classList.toggle('error', error);
}

start().catch((e) => {
  console.error(e);
  const l = $('loading');
  if (l) {
    l.textContent = `Jiffshot could not start: ${e?.message ?? e}`;
    l.classList.add('error');
  }
});

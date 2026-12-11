// potret capture screen: one copy of this page runs per display. All coordinates are CSS pixels,
// which are points: the same unit the Rust side uses for the selection.
(async () => {
  const { invoke } = window.__TAURI__.core;
  const events = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const shot = $('shot'), veil = $('veil'), sel = $('sel'), size = $('size'), bar = $('bar');
  const loupe = $('loupe'), lens = $('lens'), xy = $('xy'), hint = $('hint');
  const ctx = lens.getContext('2d');
  const inkEl = $('ink'), tools = $('tools'), note = $('note');
  const A = window.Annotate;

  const info = await invoke('overlay_info');
  // The frozen shot comes from potret://, another origin than the page. Load it with CORS (the
  // protocol sends Access-Control-Allow-Origin) so drawing it does not taint the canvas; a tainted
  // canvas would make toBlob (annotated upload) and getImageData (blur) throw.
  shot.crossOrigin = 'anonymous';
  shot.src = info.shot;
  try { await shot.decode(); } catch (_) { /* drawn later */ }
  const W = info.w, H = info.h;
  const MIN = 4;          // smallest box a drag may leave behind
  const DRAG = 3;         // pointer travel that turns a click into a drag
  const ZOOM = 8, LOUPE = 120;

  let box = null;         // {x, y, w, h} once there is a selection
  let hover = null;       // window rect under the pointer
  let mode = 'idle';      // idle | pending | drawing | adjusted | moving | resizing
  let start = null, grab = null, handle = null, last = null;
  let asking = false;

  // Annotation state. Mark coordinates are points relative to the selection's top-left.
  let model = A.createModel();
  let tool = 'select';
  let style = { colour: A.COLOURS[0], size: 4, filled: false };
  let draft = null;        // the mark being drawn
  let selected = null;     // id of the selected mark
  let dragging = null;     // {id, from, dx, dy}: a mark being moved
  let editing = null;      // {at, size, colour}: text being typed
  invoke('get_style').then((st) => {
    if (st && A.COLOURS.includes(st.colour) && A.SIZES.includes(st.size)) { style = { colour: st.colour, size: st.size, filled: !!st.filled }; }
    paintTools();
  }, () => {});
  let focused = document.hasFocus();
  window.addEventListener('focus', () => { focused = true; });
  window.addEventListener('blur', () => { focused = false; });

  const clamp = (v, a, b) => Math.min(Math.max(v, a), b);
  const norm = (a, b) => ({ x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), w: Math.abs(a.x - b.x), h: Math.abs(a.y - b.y) });
  const inside = (r, p) => r && p.x >= r.x && p.x < r.x + r.w && p.y >= r.y && p.y < r.y + r.h;
  const pt = (e) => ({ x: clamp(e.clientX, 0, W), y: clamp(e.clientY, 0, H) });

  function place(el, x, y) { el.style.left = Math.round(x) + 'px'; el.style.top = Math.round(y) + 'px'; }

  function draw() {
    const shown = mode === 'idle' || mode === 'pending' ? hover : box;
    veil.style.display = shown ? 'none' : 'block';
    hint.style.display = mode === 'idle' && !hover ? 'block' : 'none';
    if (!shown) { sel.style.display = 'none'; size.style.display = 'none'; bar.style.display = 'none'; tools.style.display = 'none'; inkEl.style.display = 'none'; return; }
    sel.style.display = 'block';
    const marked = model.marks.length > 0;
    sel.className = (shown === hover && !adjustedLike() ? 'hover' : '') + (mode === 'drawing' ? ' drawing' : '') + (adjustedLike() ? ' live' : '') + (marked ? ' locked' : tool !== 'select' ? ' tooling' : '');
    sel.style.left = shown.x + 'px'; sel.style.top = shown.y + 'px';
    sel.style.width = shown.w + 'px'; sel.style.height = shown.h + 'px';
    size.textContent = Math.round(shown.w) + ' × ' + Math.round(shown.h);
    size.style.display = 'block';
    place(size, clamp(shown.x, 4, W - 90), shown.y >= 30 ? shown.y - 28 : shown.y + 6);
    const actionable = adjustedLike();
    bar.style.display = actionable ? 'flex' : 'none';
    tools.style.display = actionable ? 'flex' : 'none';
    if (actionable) {
      // The tool bar and the action bar stack below the box, or above it when there is no room.
      const bw = bar.offsetWidth, bh = bar.offsetHeight, tw = tools.offsetWidth, th = tools.offsetHeight;
      const total = th + 6 + bh;
      const below = shown.y + shown.h + 10 + total <= H;
      const top = below ? shown.y + shown.h + 10 : shown.y >= total + 10 ? shown.y - total - 10 : Math.max(8, shown.y + shown.h - total - 10);
      const ty = below ? top : top;
      place(tools, clamp(shown.x, 8, Math.max(8, W - tw - 8)), clamp(ty, 8, H - th - 8));
      place(bar, clamp(shown.x + shown.w - bw, 8, Math.max(8, W - bw - 8)), clamp(ty + th + 6, 8, H - bh - 8));
    }
    paintInk();
  }

  // The box is "adjusted" while it can be acted on, including while a mark is being made or moved.
  function adjustedLike() { return mode === 'adjusted' || mode === 'marking' || mode === 'dragmark'; }

  const KSCALE = () => shot.naturalWidth / W;

  /** The live annotation canvas: the shot's selection plus every mark, drawn as the flatten will. */
  function paintInk() {
    const live = box && adjustedLike() && (model.marks.length > 0 || draft);
    if (!live) { inkEl.style.display = 'none'; return; }
    const marks = model.marks.map((m) => (dragging && dragging.id === m.id ? A.shifted(m, dragging.dx, dragging.dy) : m));
    if (draft) marks.push(draft);
    const k = KSCALE();
    const env = A.render(inkEl, shot, box, k, marks);
    if (!env) { inkEl.style.display = 'none'; return; }
    inkEl.style.display = 'block';
    inkEl.style.left = (box.x - env.ox / k) + 'px'; inkEl.style.top = (box.y - env.oy / k) + 'px';
    inkEl.style.width = env.w / k + 'px'; inkEl.style.height = env.h / k + 'px';
    const m = marks.find((x) => x.id === selected);
    if (m) A.drawSelection(inkEl, env, m, getComputedStyle(sel).borderTopColor);
  }

  function paintTools() {
    for (const b of tools.querySelectorAll('[data-tool]')) b.classList.toggle('on', b.dataset.tool === tool);
    for (const b of tools.querySelectorAll('[data-colour]')) b.classList.toggle('on', b.dataset.colour === style.colour);
    for (const b of tools.querySelectorAll('[data-size]')) b.classList.toggle('on', Number(b.dataset.size) === style.size);
    tools.querySelector('[data-fill]').classList.toggle('on', style.filled);
  }
  function setStyle(patch) {
    style = { ...style, ...patch };
    paintTools();
    invoke('save_style', { colour: style.colour, size: style.size, filled: style.filled }).catch(() => {});
  }
  function setTool(t) { commitNote(); selected = null; tool = t; paintTools(); draw(); }
  function resetMarks() { model = A.createModel(); draft = null; selected = null; dragging = null; editing = null; note.style.display = 'none'; }
  paintTools();

  function drawLoupe(p) {
    const live = mode === 'drawing' || mode === 'resizing';
    loupe.style.display = live && p ? 'block' : 'none';
    if (!live || !p) return;
    const k = shot.naturalWidth / W;           // image pixels per point
    const span = LOUPE / ZOOM;                 // points the lens shows
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, LOUPE, LOUPE);
    ctx.drawImage(shot, (p.x - span / 2) * k, (p.y - span / 2) * k, span * k, span * k, 0, 0, LOUPE, LOUPE);
    ctx.strokeStyle = 'rgb(0 0 0 / 0.25)'; ctx.lineWidth = 1; ctx.beginPath();
    for (let i = 0; i <= span; i++) { const o = i * ZOOM + 0.5; ctx.moveTo(o, 0); ctx.lineTo(o, LOUPE); ctx.moveTo(0, o); ctx.lineTo(LOUPE, o); }
    ctx.stroke();
    const c = Math.floor(span / 2) * ZOOM;
    ctx.strokeStyle = getComputedStyle(sel).borderTopColor;
    ctx.lineWidth = 2; ctx.strokeRect(c + 1, c + 1, ZOOM - 2, ZOOM - 2);
    xy.textContent = Math.round(p.x) + ', ' + Math.round(p.y);
    const lx = p.x + 24 + LOUPE > W ? p.x - 24 - LOUPE : p.x + 24;
    const ly = p.y + 24 + 140 > H ? p.y - 24 - 140 : p.y + 24;
    place(loupe, lx, ly);
  }

  let asked = false;
  function lookup(p) {
    last = p;
    if (asked) return;
    asked = true;
    invoke('window_at', { display: info.number, x: p.x, y: p.y }).then((r) => {
      asked = false;
      if (mode === 'idle' || mode === 'pending') { hover = r; draw(); }
      if (last !== p && (mode === 'idle')) lookup(last);
    }, () => { asked = false; });
  }

  function resize(h, p) {
    let { x, y, w, h: hh } = grab;
    let x1 = x + w, y1 = y + hh;
    if (h.includes('w')) x = p.x; if (h.includes('e')) x1 = p.x;
    if (h.includes('n')) y = p.y; if (h.includes('s')) y1 = p.y;
    // Dragging past the opposite edge flips the box and the grabbed handle with it.
    const flipX = x1 < x, flipY = y1 < y;
    box = norm({ x, y }, { x: x1, y: y1 });
    if (flipX) handle = handle.replace(/[we]/, (c) => (c === 'w' ? 'e' : 'w')), grab = { ...box };
    if (flipY) handle = handle.replace(/[ns]/, (c) => (c === 'n' ? 's' : 'n')), grab = { ...box };
  }

  document.addEventListener('mousemove', (e) => {
    const p = pt(e);
    if (!focused) { focused = true; invoke('focus_display'); }  // keys go to the display the pointer is on
    if (mode === 'pending' && Math.hypot(p.x - start.x, p.y - start.y) > DRAG) {
      mode = 'drawing'; hover = null; events.emit('potret-select', info.number);
    }
    if (mode === 'drawing') box = norm(start, p);
    else if (mode === 'marking') { updateDraft(p, e.shiftKey); }
    else if (mode === 'dragmark') {
      const q = rel(p);
      const [dx, dy] = A.clampMove(A.bbox(model.marks.find((m) => m.id === dragging.id)), q.x - dragging.from.x, q.y - dragging.from.y, box);
      dragging.dx = dx; dragging.dy = dy;
    }
    else if (mode === 'moving') box = { ...box, x: clamp(p.x - grab.dx, 0, W - box.w), y: clamp(p.y - grab.dy, 0, H - box.h) };
    else if (mode === 'resizing') resize(handle, p);
    else if (mode === 'idle') lookup(p);
    draw(); drawLoupe(p);
  });

  // A point relative to the selection, kept inside it.
  const rel = (p) => ({ x: clamp(p.x - box.x, 0, box.w), y: clamp(p.y - box.y, 0, box.h) });

  function updateDraft(p, shift) {
    const q = rel(p), a = draft.points[0];
    if (draft.kind === 'pen') { const l = draft.points[draft.points.length - 1]; if (Math.hypot(q.x - l.x, q.y - l.y) >= 1) draft.points.push(q); }
    else if (draft.kind === 'line' || draft.kind === 'arrow') draft.points = [a, shift ? clampTo(A.snap45(a, q)) : q];
    else if (draft.kind === 'highlight') draft.points = [a, A.snapHorizontal(a, q)];
    else draft.points = [a, q];
  }
  const clampTo = (q) => ({ x: clamp(q.x, 0, box.w), y: clamp(q.y, 0, box.h) });
  const newMark = (kind, q) => ({ kind, points: [q], colour: style.colour, size: style.size, filled: kind === 'rect' && style.filled, text: '' });

  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || e.target.closest('#bar, #tools, #note')) return;
    e.preventDefault();      // keeps a new text field focused and stops text selection
    commitNote();
    const p = pt(e);
    const h = e.target.closest('.h');
    const marked = model.marks.length > 0;
    if (mode === 'adjusted' && h && !marked) { mode = 'resizing'; handle = h.dataset.h; grab = { ...box }; }
    else if (mode === 'adjusted' && inside(box, p)) {
      const q = rel(p);
      const hit = A.hitTop(model.marks, q);
      if (hit) { selected = hit.id; mode = 'dragmark'; dragging = { id: hit.id, from: q, dx: 0, dy: 0 }; }
      else if (tool === 'select') {
        selected = null;
        if (!marked) { mode = 'moving'; grab = { dx: p.x - box.x, dy: p.y - box.y }; }
      } else if (tool === 'text') { selected = null; startNote(q); }
      else if (tool === 'step') { selected = null; model.add(newMark('step', q)); }
      else { selected = null; draft = newMark(tool, q); if (tool !== 'pen') draft.points.push({ ...q }); mode = 'marking'; }
    }
    else if (mode === 'adjusted' && marked) { selected = null; }      // locked: no new selection
    else { mode = 'pending'; start = p; box = null; }
    draw();
  });

  // ---- text ----
  function startNote(q) {
    editing = { at: q, size: style.size, colour: style.colour };
    note.value = '';
    fitNote();
    note.style.display = 'block';
    setTimeout(() => note.focus(), 0);
  }
  function fitNote() {
    const t = A.textLayout({ text: note.value || ' ', size: editing.size });
    note.style.left = (box.x + editing.at.x) + 'px'; note.style.top = (box.y + editing.at.y) + 'px';
    note.style.width = Math.max(t.w, 24) + 'px'; note.style.height = t.h + 'px';
    note.style.padding = `${t.padY}px ${t.padX}px`; note.style.font = t.font; note.style.lineHeight = t.lh + 'px';
    note.style.background = editing.colour; note.style.color = A.ink(editing.colour);
  }
  note.addEventListener('input', () => { if (editing) fitNote(); });
  /** Turn the text being typed into a mark (or drop it when empty). */
  function commitNote() {
    if (!editing) return;
    const e = editing; editing = null;
    note.style.display = 'none';
    const text = note.value.replace(/\s+$/, '');
    if (text) model.add({ kind: 'text', points: [e.at], colour: e.colour, size: e.size, filled: false, text });
    draw();
  }

  document.addEventListener('mouseup', (e) => {
    const p = pt(e);
    if (mode === 'pending') {
      // A click without a drag selects the window under the pointer.
      if (hover) { box = { ...hover }; mode = 'adjusted'; events.emit('potret-select', info.number); } else { mode = 'idle'; }
    } else if (mode === 'marking') {
      const d = draft; draft = null; mode = 'adjusted';
      const long = d.kind === 'pen' || Math.hypot(d.points[1] ? d.points[1].x - d.points[0].x : 0, d.points[1] ? d.points[1].y - d.points[0].y : 0) >= 3;
      if (long) model.add(d);
    } else if (mode === 'dragmark') {
      const d = dragging; dragging = null; mode = 'adjusted';
      if (d.dx || d.dy) model.move(d.id, d.dx, d.dy, box);
    } else if (mode === 'drawing' || mode === 'resizing' || mode === 'moving') {
      mode = box && box.w >= MIN && box.h >= MIN ? 'adjusted' : 'idle';
      if (mode === 'idle') box = null;
    }
    draw(); drawLoupe(p);
    if (mode === 'idle') lookup(p);
  });

  async function act(action) {
    if (!box || asking) return;
    commitNote();
    asking = true;
    if (model.marks.length === 0) {
      // No marks: the unchanged v0.2.0 path, cropped in Rust.
      await invoke('act', { display: info.number, rect: box, action });
      return;
    }
    // Marks: burn them into the selection's pixels here; only this flattened image leaves the page.
    const off = document.createElement('canvas');
    if (!A.render(off, shot, box, KSCALE(), model.marks)) { asking = false; return; }
    try {
      const blob = await new Promise((done, fail) => off.toBlob((b) => (b ? done(b) : fail(new Error('empty image'))), 'image/png'));
      const bytes = new Uint8Array(await blob.arrayBuffer());
      await invoke('act_png', bytes, { headers: { display: String(info.number), action } });
    } catch (err) {
      asking = false;
      console.error('potret: could not send the annotated image', err);
    }
  }

  bar.addEventListener('click', (e) => { const b = e.target.closest('button'); if (b) act(b.dataset.act); });
  tools.addEventListener('mousedown', (e) => e.preventDefault());
  tools.addEventListener('click', (e) => {
    const b = e.target.closest('button');
    if (!b) return;
    if (b.dataset.tool) setTool(b.dataset.tool);
    else if (b.dataset.colour) setStyle({ colour: b.dataset.colour });
    else if (b.dataset.size) setStyle({ size: Number(b.dataset.size) });
    else if ('fill' in b.dataset) { if (tool !== 'rect') setTool('rect'); setStyle({ filled: !style.filled }); }
  });

  const TOOL_KEYS = { a: 'arrow', r: 'rect', h: 'highlight', t: 'text', n: 'step', b: 'blur', p: 'pen', l: 'line', v: 'select' };

  /** Esc, from the keyboard or the global shortcut: leave text, then deselect, then cancel. Returns whether the page used it. */
  function escape() {
    if (editing) { commitNote(); draw(); return true; }
    if (selected !== null) { selected = null; draw(); return true; }
    return false;
  }

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.preventDefault(); if (!escape()) invoke('cancel'); return; }
    if (editing) {
      if (e.key === 'Enter' && !e.shiftKey && !e.altKey && !e.metaKey) { e.preventDefault(); commitNote(); }
      return;      // everything else is typing
    }
    if (mode !== 'adjusted') return;
    const k = e.key.toLowerCase();
    if (e.metaKey && k === 'z') { e.preventDefault(); selected = null; (e.shiftKey ? model.redo() : model.undo()); draw(); }
    else if (e.key === 'Enter') { e.preventDefault(); act(e.altKey ? 'markdown' : 'upload'); }
    else if (e.metaKey && k === 'c') { e.preventDefault(); act('copy'); }
    else if (e.metaKey || e.ctrlKey || e.altKey) { /* not ours */ }
    else if ((e.key === 'Delete' || e.key === 'Backspace') && selected !== null) { e.preventDefault(); model.remove(selected); selected = null; draw(); }
    else if (k === 'f') { if (tool !== 'rect') setTool('rect'); setStyle({ filled: !style.filled }); }
    else if (TOOL_KEYS[k]) setTool(TOOL_KEYS[k]);
    else if (k >= '1' && k <= '5') setStyle({ colour: A.COLOURS[Number(k) - 1] });
    else if (k === '[') setStyle({ size: A.SIZES[Math.max(0, A.SIZES.indexOf(style.size) - 1)] });
    else if (k === ']') setStyle({ size: A.SIZES[Math.min(A.SIZES.length - 1, A.SIZES.indexOf(style.size) + 1)] });
  });

  // The global Esc asks the pages first; a page that used it says so, otherwise Rust cancels.
  events.listen('potret-escape', () => { if (escape()) invoke('escape_handled'); });

  // One selection lives on one display: starting one elsewhere clears this display's box.
  events.listen('potret-select', (e) => {
    if (e.payload !== info.number && (box || hover)) { box = null; hover = null; mode = 'idle'; resetMarks(); draw(); drawLoupe(null); }
  });

  // With a menu present, the system may turn ⌘C into a copy event instead of a keydown.
  document.addEventListener('copy', (e) => { if (editing) return; e.preventDefault(); if (mode === 'adjusted') act('copy'); });

  document.addEventListener('contextmenu', (e) => e.preventDefault());
  window.focus();
  if (info.cursor) lookup(info.cursor);
  draw();
})();

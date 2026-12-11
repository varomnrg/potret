// potret capture screen: one copy of this page runs per display. All coordinates are CSS pixels,
// which are points: the same unit the Rust side uses for the selection.
(async () => {
  const { invoke } = window.__TAURI__.core;
  const events = window.__TAURI__.event;
  const $ = (id) => document.getElementById(id);
  const shot = $('shot'), veil = $('veil'), sel = $('sel'), size = $('size'), bar = $('bar');
  const loupe = $('loupe'), lens = $('lens'), xy = $('xy'), hint = $('hint');
  const ctx = lens.getContext('2d');

  const info = await invoke('overlay_info');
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
    if (!shown) { sel.style.display = 'none'; size.style.display = 'none'; bar.style.display = 'none'; return; }
    sel.style.display = 'block';
    sel.className = (shown === hover && mode !== 'adjusted' ? 'hover' : '') + (mode === 'drawing' ? ' drawing' : '') + (mode === 'adjusted' ? ' live' : '');
    sel.style.left = shown.x + 'px'; sel.style.top = shown.y + 'px';
    sel.style.width = shown.w + 'px'; sel.style.height = shown.h + 'px';
    size.textContent = Math.round(shown.w) + ' × ' + Math.round(shown.h);
    size.style.display = 'block';
    place(size, clamp(shown.x, 4, W - 90), shown.y >= 30 ? shown.y - 28 : shown.y + 6);
    const actionable = mode === 'adjusted';
    bar.style.display = actionable ? 'flex' : 'none';
    if (actionable) {
      const bw = bar.offsetWidth, bh = bar.offsetHeight;
      const below = shown.y + shown.h + 10 + bh <= H;
      const y = below ? shown.y + shown.h + 10 : shown.y >= bh + 10 ? shown.y - bh - 10 : shown.y + shown.h - bh - 10;
      place(bar, clamp(shown.x + shown.w - bw, 8, Math.max(8, W - bw - 8)), clamp(y, 8, H - bh - 8));
    }
  }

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
    else if (mode === 'moving') box = { ...box, x: clamp(p.x - grab.dx, 0, W - box.w), y: clamp(p.y - grab.dy, 0, H - box.h) };
    else if (mode === 'resizing') resize(handle, p);
    else if (mode === 'idle') lookup(p);
    draw(); drawLoupe(p);
  });

  document.addEventListener('mousedown', (e) => {
    if (e.button !== 0 || e.target.closest('#bar')) return;
    const p = pt(e);
    const h = e.target.closest('.h');
    if (mode === 'adjusted' && h) { mode = 'resizing'; handle = h.dataset.h; grab = { ...box }; }
    else if (mode === 'adjusted' && inside(box, p)) { mode = 'moving'; grab = { dx: p.x - box.x, dy: p.y - box.y }; }
    else { mode = 'pending'; start = p; box = null; }
    draw();
  });

  document.addEventListener('mouseup', (e) => {
    const p = pt(e);
    if (mode === 'pending') {
      // A click without a drag selects the window under the pointer.
      if (hover) { box = { ...hover }; mode = 'adjusted'; events.emit('potret-select', info.number); } else { mode = 'idle'; }
    } else if (mode === 'drawing' || mode === 'resizing' || mode === 'moving') {
      mode = box && box.w >= MIN && box.h >= MIN ? 'adjusted' : 'idle';
      if (mode === 'idle') box = null;
    }
    draw(); drawLoupe(p);
    if (mode === 'idle') lookup(p);
  });

  async function act(action) {
    if (!box || asking) return;
    asking = true;
    await invoke('act', { display: info.number, rect: box, action });
  }

  bar.addEventListener('click', (e) => { const b = e.target.closest('button'); if (b) act(b.dataset.act); });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') { e.preventDefault(); invoke('cancel'); }
    else if (e.key === 'Enter' && mode === 'adjusted') { e.preventDefault(); act(e.altKey ? 'markdown' : 'upload'); }
    else if ((e.key === 'c' || e.key === 'C') && e.metaKey && mode === 'adjusted') { e.preventDefault(); act('copy'); }
  });

  // One selection lives on one display: starting one elsewhere clears this display's box.
  events.listen('potret-select', (e) => {
    if (e.payload !== info.number && (box || hover)) { box = null; hover = null; mode = 'idle'; draw(); drawLoupe(null); }
  });

  // With a menu present, the system may turn ⌘C into a copy event instead of a keydown.
  document.addEventListener('copy', (e) => { e.preventDefault(); if (mode === 'adjusted') act('copy'); });

  document.addEventListener('contextmenu', (e) => e.preventDefault());
  window.focus();
  if (info.cursor) lookup(info.cursor);
  draw();
})();

// potret annotation model and renderer. Plain browser script (no modules) shared by the capture
// screen (overlay.js) and the headless model tests (annotate.test.html). Coordinates of a mark are
// CSS points relative to the top-left of the selection; `k` is image pixels per point.
(() => {
  const COLOURS = ['#e5383b', '#f6c90e', '#2f9e44', '#1c7ed6', '#111111'];
  const SIZES = [2, 4, 8];
  const BLOCK = 12;                       // blur block, points: 12 px at 1x, 24 px at 2x
  const FONT = { 2: 14, 4: 20, 8: 32 };   // text size in points per thickness
  const KINDS = ['arrow', 'rect', 'highlight', 'text', 'step', 'blur', 'pen', 'line'];

  // ---- model: immutable mark lists with undo/redo ----
  function createModel() {
    let marks = [], undo = [], redo = [], nextId = 1;
    const commit = (next) => { undo.push(marks); redo = []; marks = next; };
    return {
      get marks() { return marks; },
      get canUndo() { return undo.length > 0; },
      get canRedo() { return redo.length > 0; },
      /** Add a mark. A step gets the lowest number not in use, so undoing or deleting step k frees k. */
      add(mark) {
        const m = { ...mark, points: mark.points.map((p) => ({ x: p.x, y: p.y })), id: nextId++ };
        if (m.kind === 'step') {
          const used = new Set(marks.filter((x) => x.kind === 'step').map((x) => x.n));
          let n = 1; while (used.has(n)) n++;
          m.n = n;
        }
        commit([...marks, m]);
        return m;
      },
      remove(id) {
        if (!marks.some((m) => m.id === id)) return false;
        commit(marks.filter((m) => m.id !== id));
        return true;
      },
      /** Move a mark by (dx, dy), kept inside `bounds` {w, h} when given. Returns false if nothing moved. */
      move(id, dx, dy, bounds) {
        const m = marks.find((x) => x.id === id);
        if (!m) return false;
        if (bounds) { [dx, dy] = clampMove(bbox(m), dx, dy, bounds); }
        if (dx === 0 && dy === 0) return false;
        commit(marks.map((x) => (x.id === id ? shifted(x, dx, dy) : x)));
        return true;
      },
      undo() { if (!undo.length) return false; redo.push(marks); marks = undo.pop(); return true; },
      redo() { if (!redo.length) return false; undo.push(marks); marks = redo.pop(); return true; },
    };
  }

  const shifted = (m, dx, dy) => ({ ...m, points: m.points.map((p) => ({ x: p.x + dx, y: p.y + dy })) });
  function clampMove(bb, dx, dy, bounds) {
    const lo = (v, min, max) => (max - min < 0 ? 0 : Math.min(Math.max(v, min), max));
    return [lo(dx, -bb.x, bounds.w - (bb.x + bb.w)), lo(dy, -bb.y, bounds.h - (bb.y + bb.h))];
  }

  // ---- geometry ----
  let mctx = null;
  function measureWidth(font, s) {
    mctx = mctx || document.createElement('canvas').getContext('2d');
    mctx.font = font;
    return mctx.measureText(s).width;
  }
  const lum = (hex) => {
    const c = [1, 3, 5].map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
      .map((v) => (v <= 0.03928 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
  };
  /** White or black text, whichever contrasts better with the fill. */
  const ink = (fill) => { const l = lum(fill); return (1.05) / (l + 0.05) > (l + 0.05) / 0.05 ? '#ffffff' : '#000000'; };

  function textLayout(m) {
    const fs = FONT[m.size] || FONT[4];
    const font = `600 ${fs}px -apple-system, system-ui, "Helvetica Neue", Arial, sans-serif`;
    const lines = (m.text || '').split('\n');
    const w = Math.max(...lines.map((l) => measureWidth(font, l)), fs * 0.5);
    const padX = fs * 0.35, padY = fs * 0.2, lh = fs * 1.25;
    return { fs, font, lines, lh, padX, padY, w: w + 2 * padX, h: lines.length * lh + 2 * padY };
  }
  const stepRadius = (m) => 8 + m.size * 2;
  const highlightWidth = (m) => m.size * 4;
  const headLength = (m) => Math.max(10, m.size * 4);

  /** Bounding box {x, y, w, h} of a mark, in selection points. */
  function bbox(m) {
    const xs = m.points.map((p) => p.x), ys = m.points.map((p) => p.y);
    const x0 = Math.min(...xs), y0 = Math.min(...ys), x1 = Math.max(...xs), y1 = Math.max(...ys);
    const pad = (v) => ({ x: x0 - v, y: y0 - v, w: x1 - x0 + 2 * v, h: y1 - y0 + 2 * v });
    switch (m.kind) {
      case 'text': { const t = textLayout(m); return { x: x0, y: y0, w: t.w, h: t.h }; }
      case 'step': { const r = stepRadius(m); return { x: x0 - r, y: y0 - r, w: 2 * r, h: 2 * r }; }
      case 'blur': return pad(0);
      case 'rect': return pad(m.filled ? 0 : m.size / 2);
      case 'highlight': return pad(highlightWidth(m) / 2);
      case 'arrow': return pad(Math.max(m.size / 2, headLength(m) / 2));
      default: return pad(m.size / 2);
    }
  }

  function segDist(p, a, b) {
    const dx = b.x - a.x, dy = b.y - a.y, l2 = dx * dx + dy * dy;
    const t = l2 ? Math.min(Math.max(((p.x - a.x) * dx + (p.y - a.y) * dy) / l2, 0), 1) : 0;
    return Math.hypot(p.x - (a.x + t * dx), p.y - (a.y + t * dy));
  }
  const within = (bb, p) => p.x >= bb.x && p.x <= bb.x + bb.w && p.y >= bb.y && p.y <= bb.y + bb.h;

  /** Whether point `p` (selection points) is on mark `m`. Strokes need a near miss; outlines only count on the line. */
  function hits(m, p, tol = 6) {
    switch (m.kind) {
      case 'text': case 'step': case 'blur': return within(bbox(m), p);
      case 'rect': {
        if (m.filled) return within(bbox(m), p);
        const [a, b] = m.points;
        const c = [{ x: a.x, y: a.y }, { x: b.x, y: a.y }, { x: b.x, y: b.y }, { x: a.x, y: b.y }];
        return c.some((q, i) => segDist(p, q, c[(i + 1) % 4]) <= Math.max(tol, m.size / 2 + 3));
      }
      default: {
        const w = (m.kind === 'highlight' ? highlightWidth(m) : m.size) / 2;
        const pts = m.points.length === 1 ? [m.points[0], m.points[0]] : m.points;
        for (let i = 0; i + 1 < pts.length; i++) if (segDist(p, pts[i], pts[i + 1]) <= Math.max(tol, w)) return true;
        return false;
      }
    }
  }
  /** The topmost mark under `p`, or null. */
  function hitTop(marks, p) {
    for (let i = marks.length - 1; i >= 0; i--) if (hits(marks[i], p)) return marks[i];
    return null;
  }

  /** Snap `b` so that a→b is a multiple of 45°. */
  function snap45(a, b) {
    const dx = b.x - a.x, dy = b.y - a.y, len = Math.hypot(dx, dy);
    const step = Math.PI / 4, ang = Math.round(Math.atan2(dy, dx) / step) * step;
    return { x: a.x + len * Math.cos(ang), y: a.y + len * Math.sin(ang) };
  }
  /** Flatten a stroke that is within `deg` of horizontal onto the horizontal. */
  function snapHorizontal(a, b, deg = 8) {
    const ang = Math.abs(Math.atan2(b.y - a.y, b.x - a.x)) * 180 / Math.PI;
    return ang <= deg || ang >= 180 - deg ? { x: b.x, y: a.y } : b;
  }

  /** The pixel rectangle of a selection in points; mirrors potret-core's `pixel_rect`. null when empty. */
  function pixelRect(rect, k, imgW, imgH) {
    if (![rect.x, rect.y, rect.w, rect.h, k].every(Number.isFinite) || k <= 0) return null;
    const edge = (start, len, max) => {
      const a = Math.round(start * k), b = a + Math.round(len * k);
      return [Math.min(Math.max(a, 0), max), Math.min(Math.max(b, 0), max)];
    };
    const [x0, x1] = edge(rect.x, rect.w, imgW), [y0, y1] = edge(rect.y, rect.h, imgH);
    return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
  }

  // ---- rendering ----
  /** Whole-pixel rectangle (rounded outwards) covering a mark's two corner points. */
  function outerPixels(m, env) {
    const [a, b] = m.points;
    const x0 = Math.max(0, Math.floor(Math.min(a.x, b.x) * env.k + env.ox));
    const y0 = Math.max(0, Math.floor(Math.min(a.y, b.y) * env.k + env.oy));
    const x1 = Math.min(env.w, Math.ceil(Math.max(a.x, b.x) * env.k + env.ox));
    const y1 = Math.min(env.h, Math.ceil(Math.max(a.y, b.y) * env.k + env.oy));
    return x1 > x0 && y1 > y0 ? { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } : null;
  }

  /** Pixelate what is already drawn inside the box: blocks of 12 pt, each one average colour. */
  function drawBlur(ctx, m, env) {
    const r = outerPixels(m, env);
    if (!r) return;
    const B = Math.max(2, Math.round(BLOCK * env.k));
    const img = ctx.getImageData(r.x, r.y, r.w, r.h), d = img.data;
    for (let by = 0; by < r.h; by += B) {
      for (let bx = 0; bx < r.w; bx += B) {
        const bw = Math.min(B, r.w - bx), bh = Math.min(B, r.h - by);
        const s = [0, 0, 0, 0];
        for (let y = by; y < by + bh; y++) for (let x = bx; x < bx + bw; x++) {
          const i = (y * r.w + x) * 4;
          s[0] += d[i]; s[1] += d[i + 1]; s[2] += d[i + 2]; s[3] += d[i + 3];
        }
        const n = bw * bh, avg = s.map((v) => Math.round(v / n));
        for (let y = by; y < by + bh; y++) for (let x = bx; x < bx + bw; x++) {
          const i = (y * r.w + x) * 4;
          d[i] = avg[0]; d[i + 1] = avg[1]; d[i + 2] = avg[2]; d[i + 3] = avg[3];
        }
      }
    }
    ctx.putImageData(img, r.x, r.y);
  }

  function drawMark(ctx, m, env) {
    ctx.save();
    ctx.setTransform(env.k, 0, 0, env.k, env.ox, env.oy);
    ctx.lineCap = 'round'; ctx.lineJoin = 'round';
    ctx.strokeStyle = m.colour; ctx.fillStyle = m.colour; ctx.lineWidth = m.size;
    const [a, b] = m.points;
    switch (m.kind) {
      case 'line': ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke(); break;
      case 'arrow': {
        const len = Math.hypot(b.x - a.x, b.y - a.y);
        if (len < 0.5) break;
        const L = Math.min(headLength(m), len), ang = Math.atan2(b.y - a.y, b.x - a.x), spread = Math.PI / 7;
        const base = { x: b.x - L * 0.8 * Math.cos(ang), y: b.y - L * 0.8 * Math.sin(ang) };
        ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(base.x, base.y); ctx.stroke();
        ctx.beginPath(); ctx.moveTo(b.x, b.y);
        ctx.lineTo(b.x - L * Math.cos(ang - spread), b.y - L * Math.sin(ang - spread));
        ctx.lineTo(b.x - L * Math.cos(ang + spread), b.y - L * Math.sin(ang + spread));
        ctx.closePath(); ctx.fill(); ctx.lineWidth = 1; ctx.stroke();
        break;
      }
      case 'highlight':
        ctx.globalAlpha = 0.35; ctx.lineCap = 'butt'; ctx.lineWidth = highlightWidth(m);
        ctx.beginPath(); ctx.moveTo(a.x, a.y); ctx.lineTo(b.x, b.y); ctx.stroke();
        break;
      case 'rect':
        if (m.filled) {
          // Whole pixels, rounded outwards: a redact is fully opaque with no half-covered edge.
          const r = outerPixels(m, env);
          if (r) { ctx.setTransform(1, 0, 0, 1, 0, 0); ctx.fillRect(r.x, r.y, r.w, r.h); }
        } else {
          ctx.lineJoin = 'miter';
          ctx.strokeRect(Math.min(a.x, b.x), Math.min(a.y, b.y), Math.abs(b.x - a.x), Math.abs(b.y - a.y));
        }
        break;
      case 'pen': {
        const p = m.points;
        if (p.length === 1) { ctx.beginPath(); ctx.arc(p[0].x, p[0].y, m.size / 2, 0, 2 * Math.PI); ctx.fill(); break; }
        ctx.beginPath(); ctx.moveTo(p[0].x, p[0].y);
        for (let i = 1; i < p.length - 1; i++) ctx.quadraticCurveTo(p[i].x, p[i].y, (p[i].x + p[i + 1].x) / 2, (p[i].y + p[i + 1].y) / 2);
        ctx.lineTo(p[p.length - 1].x, p[p.length - 1].y); ctx.stroke();
        break;
      }
      case 'step': {
        const r = stepRadius(m);
        ctx.beginPath(); ctx.arc(a.x, a.y, r, 0, 2 * Math.PI); ctx.fill();
        ctx.fillStyle = ink(m.colour); ctx.font = `700 ${r * 1.15}px -apple-system, system-ui, Arial, sans-serif`;
        ctx.textAlign = 'center'; ctx.textBaseline = 'middle';
        ctx.fillText(String(m.n), a.x, a.y + r * 0.06);
        break;
      }
      case 'text': {
        const t = textLayout(m);
        ctx.beginPath(); ctx.roundRect(a.x, a.y, t.w, t.h, t.fs * 0.25); ctx.fill();
        ctx.fillStyle = ink(m.colour); ctx.font = t.font; ctx.textBaseline = 'middle'; ctx.textAlign = 'left';
        t.lines.forEach((l, i) => ctx.fillText(l, a.x + t.padX, a.y + t.padY + t.lh * (i + 0.5)));
        break;
      }
      default: break;
    }
    ctx.restore();
    if (m.kind === 'blur') drawBlur(ctx, m, env);   // reads the pixels drawn so far, so it also hides earlier marks
  }

  /**
   * Draw the selection `box` (points) of `img` and then `marks` onto `canvas`, sized to the
   * selection's pixel rectangle. Used both for the live view and for the flattened image, so what
   * is on screen is what is sent. Returns false when the selection has no pixels.
   */
  function render(canvas, img, box, k, marks) {
    const iw = img.naturalWidth || img.width, ih = img.naturalHeight || img.height;
    const px = pixelRect(box, k, iw, ih);
    if (!px) return false;
    if (canvas.width !== px.w) canvas.width = px.w;
    if (canvas.height !== px.h) canvas.height = px.h;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.imageSmoothingEnabled = false;
    ctx.clearRect(0, 0, px.w, px.h);
    ctx.drawImage(img, px.x, px.y, px.w, px.h, 0, 0, px.w, px.h);
    const env = { k, ox: box.x * k - px.x, oy: box.y * k - px.y, w: px.w, h: px.h };
    for (const m of marks) drawMark(ctx, m, env);
    return env;
  }

  /** Outline a mark's bounding box (live view only, never flattened). */
  function drawSelection(canvas, env, m, colour) {
    const ctx = canvas.getContext('2d');
    const bb = bbox(m);
    ctx.save();
    ctx.setTransform(env.k, 0, 0, env.k, env.ox, env.oy);
    ctx.strokeStyle = colour; ctx.lineWidth = 1.5; ctx.setLineDash([5, 3]);
    ctx.strokeRect(bb.x - 3, bb.y - 3, bb.w + 6, bb.h + 6);
    ctx.restore();
  }

  window.Annotate = {
    COLOURS, SIZES, KINDS, BLOCK, FONT, createModel, bbox, hits, hitTop, snap45, snapHorizontal,
    pixelRect, render, drawSelection, textLayout, ink, shifted, clampMove,
  };
})();

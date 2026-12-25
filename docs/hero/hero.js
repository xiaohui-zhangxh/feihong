/* Deterministic timeline for the Feihong hero animation.
 * Everything is a pure function of t (seconds) so the renderer can step frame by frame.
 */
(() => {
  const A = window.HERO_ASSETS;
  const $ = (id) => document.getElementById(id);

  const clamp = (v, a = 0, b = 1) => Math.min(b, Math.max(a, v));
  const lerp = (a, b, u) => a + (b - a) * u;
  const seg = (t, a, b) => clamp((t - a) / (b - a));
  const ease = {
    outCubic: (u) => 1 - Math.pow(1 - u, 3),
    outQuint: (u) => 1 - Math.pow(1 - u, 5),
    inOutCubic: (u) => (u < 0.5 ? 4 * u * u * u : 1 - Math.pow(-2 * u + 2, 3) / 2),
    inOutSine: (u) => -(Math.cos(Math.PI * u) - 1) / 2,
    outQuad: (u) => 1 - (1 - u) * (1 - u),
  };

  // 0 outside [a, d], eases in on [a, b], stays 1 on [b, c], eases out on [c, d]
  const envelope = (t, a, b, c, d) => {
    if (t <= a || t >= d) return 0;
    if (t < b) return ease.inOutSine(seg(t, a, b));
    if (t <= c) return 1;
    return 1 - ease.inOutSine(seg(t, c, d));
  };

  // ---------------------------------------------------------------- timeline
  const TL = {
    // Act 1 — 羊皮纸 · 居中：点击拆信、阅读、点击「折起」
    pFly: [0.18, 1.88],
    pRest: [1.88, 2.4],
    pOpen: [2.4, 3.2],
    pHold: [3.2, 4.56],
    pClose: [4.56, 5.91],

    // Act 2 — 光讯（右上角）+ 尺素（左下角）：自动打开、自动消失
    sFly: [5.72, 6.92],
    sOpen: [6.92, 7.57],
    sHold: [7.57, 8.5],
    sClose: [8.5, 9.72],

    fFly: [6.12, 7.32],
    fOpen: [7.32, 7.97],
    fHold: [7.97, 9.02],
    fClose: [9.02, 10.32],

    // Finale — 品牌与主题
    lockIn: [9.92, 10.7],
    lockOut: [11.95, 12.5],
    total: 12.6,
  };
  window.HERO_TOTAL = TL.total;

  // ----------------------------------------------------------- frame layers
  class Layer {
    constructor(theme) {
      this.info = A.themes[theme];
      this.scale = this.info.scale;
      this.el = $('frame-' + theme);
      this.img = this.el.querySelector('img');
      this.src = '';
    }
    // The frame element sits at the anchor point where the 950x775 logical frame's centre
    // lands on the desktop; crop rects are in 2x capture pixels. Assets are exported at
    // 2x of their CSS size, so they map 1:1 onto Retina pixels without resampling.
    apply(src, crop) {
      if (this.src !== src) {
        this.src = src;
        this.img.src = src;
      }
      const [x, y, w, h] = crop;
      const sc = this.scale;
      const s = this.img.style;
      s.left = (x / 2 - 475) * sc + 'px';
      s.top = (y / 2 - 387.5) * sc + 'px';
      s.width = (w / 2) * sc + 'px';
      s.height = (h / 2) * sc + 'px';
      this.el.style.display = 'block';
    }
    still(phase) {
      const st = this.info.stills[phase];
      this.apply('build/' + st.src, st.crop);
    }
    clip(name, u) {
      const c = this.info.clips[name];
      const idx = Math.floor(clamp(u, 0, 0.999999) * c.n);
      this.apply(`build/${c.dir}/${String(idx).padStart(3, '0')}.webp`, c.crop);
    }
    hide() {
      this.el.style.display = 'none';
      this.src = '';
      this.img.removeAttribute('src');
    }
  }
  const layers = {
    parchment: new Layer('parchment'),
    signal: new Layer('signal'),
    feather: new Layer('feather'),
  };

  function showFlow(layer, t, c) {
    if (t < c.fly[0] || t >= c.close[1]) return layer.hide();
    if (t < c.fly[1]) return layer.clip('fly', seg(t, ...c.fly));
    if (t < c.open[0]) return layer.still('rest');
    if (t < c.open[1]) return layer.clip('opening', seg(t, ...c.open));
    if (t < c.hold[1]) return layer.still('open');
    return layer.clip('closing', seg(t, ...c.close));
  }

  // --------------------------------------------------------------- captions
  function setFade(el, o, y) {
    el.style.opacity = o.toFixed(4);
    el.style.transform = `translateY(${y.toFixed(2)}px)`;
    el.style.visibility = o <= 0.0005 ? 'hidden' : 'visible';
  }
  function captionWindow(t, a, b, c, d) {
    if (t <= a || t >= d) return { o: 0, settle: 0, leave: 0 };
    const settle = ease.outCubic(seg(t, a, b));
    if (t < b) return { o: settle, settle, leave: 0 };
    if (t <= c) return { o: 1, settle: 1, leave: 0 };
    const leave = ease.inOutSine(seg(t, c, d));
    return { o: 1 - leave, settle: 1, leave };
  }

  // ---------------------------------------------------------------- cursor
  const POINTER = {
    seal: { x: 600, y: 345.5 },      // parchment wax seal
    fold: { x: 741, y: 497.5 },      // 「折起」 button on the open parchment card
  };
  const CURSOR_MOVES = [
    {
      tIn: [1.74, 1.88], tMove: [1.88, 2.32], tOut: [2.54, 2.86], click: 2.4,
      from: { x: 796, y: 596 }, to: POINTER.seal, bend: -34, drift: { x: 15, y: 16 },
    },
    {
      tIn: [3.92, 4.06], tMove: [4.06, 4.5], tOut: [4.7, 5.02], click: 4.56,
      from: { x: 846, y: 590 }, to: POINTER.fold, bend: -22, drift: { x: 15, y: 14 },
    },
  ];
  function cursorState(t) {
    for (const m of CURSOR_MOVES) {
      if (t < m.tIn[0] || t > m.tOut[1]) continue;
      const o = t < m.tIn[1]
        ? ease.outCubic(seg(t, m.tIn[0], m.tIn[1]))
        : t > m.tOut[0] ? 1 - ease.inOutSine(seg(t, m.tOut[0], m.tOut[1])) : 1;
      let u = ease.inOutCubic(seg(t, m.tMove[0], m.tMove[1]));
      // gentle quadratic arc so the pointer doesn't move on a ruler line
      const dx = m.to.x - m.from.x, dy = m.to.y - m.from.y;
      const len = Math.hypot(dx, dy) || 1;
      const nx = -dy / len, ny = dx / len;
      const arc = Math.sin(Math.PI * u) * m.bend;
      let x = m.from.x + dx * u + nx * arc;
      let y = m.from.y + dy * u + ny * arc;
      if (t > m.click + 0.14) {
        const d = ease.inOutSine(seg(t, m.click + 0.14, m.tOut[1]));
        x += m.drift.x * d;
        y += m.drift.y * d;
      }
      const press = t >= m.click - 0.07 && t <= m.click + 0.09;
      return { x, y, o, press };
    }
    return null;
  }

  function setRipple(el, t, clickAt, x, y) {
    el.style.left = x + 'px';
    el.style.top = y + 'px';
    const p = (t - clickAt) / 0.56;
    if (p < 0 || p > 1) {
      el.style.display = 'none';
      return;
    }
    el.style.display = 'block';
    const ring = (node, delay, scaleMax) => {
      const q = clamp((p - delay) / (1 - delay));
      if (q <= 0) { node.style.opacity = 0; return; }
      const s = 0.32 + scaleMax * ease.outCubic(q);
      node.style.transform = `scale(${s.toFixed(3)})`;
      node.style.opacity = (Math.pow(1 - q, 1.5) * 0.9).toFixed(3);
    };
    ring(el.querySelector('.r1'), 0, 2.9);
    ring(el.querySelector('.r2'), 0.08, 3.6);
    const core = el.querySelector('.core');
    const cq = clamp(p * 2.4);
    core.style.transform = `scale(${(0.5 + 1.7 * ease.outCubic(cq)).toFixed(3)})`;
    core.style.opacity = (Math.pow(1 - cq, 2) * 0.95).toFixed(3);
  }

  // ------------------------------------------------------------- main seek
  const els = {
    glock: $('glow-lock'), scrim: $('scrim'),
    trayDot: $('trayDot'), dust: $('dust'),
    capA1: $('capA1'), capA2: $('capA2'), capB: $('capB'),
    lockup: $('lockup'),
    cursor: $('cursor'), click1: $('click1'), click2: $('click2'),
  };

  // ---------------------------------------------------------- floating dust
  // Seeded motes whose drift is periodic in the loop length, so the loop seam is exact.
  const DUST = (() => {
    let s = 20261225;
    const rnd = () => { s = (s * 1664525 + 1013904223) >>> 0; return s / 4294967296; };
    const motes = [];
    for (let i = 0; i < 26; i++) {
      const el = document.createElement('span');
      el.className = 'dust';
      const size = 1.1 + rnd() * 1.4;
      el.style.width = el.style.height = size.toFixed(2) + 'px';
      const warm = rnd() < 0.72;
      el.style.background = warm ? '#ffe8c2' : '#d2ecf6';
      el.style.boxShadow = warm ? '0 0 6px rgba(255,220,160,0.55)' : '0 0 6px rgba(170,220,240,0.5)';
      els.dust.appendChild(el);
      motes.push({
        el,
        x: 40 + rnd() * 1120,
        y: 56 + rnd() * 560,
        ax: 8 + rnd() * 14,
        ay: 5 + rnd() * 9,
        kx: 1 + Math.floor(rnd() * 2),
        ky: 1 + Math.floor(rnd() * 2),
        kt: 2 + Math.floor(rnd() * 3),
        ph: rnd() * Math.PI * 2,
        base: 0.08 + rnd() * 0.14,
      });
    }
    return motes;
  })();

  function seek(t) {
    const ang = (2 * Math.PI * t) / TL.total;
    for (const m of DUST) {
      const x = m.x + Math.sin(ang * m.kx + m.ph) * m.ax;
      const y = m.y + Math.cos(ang * m.ky + m.ph * 1.3) * m.ay;
      const tw = 0.62 + 0.38 * Math.sin(ang * m.kt + m.ph * 0.7);
      m.el.style.transform = `translate(${x.toFixed(2)}px, ${y.toFixed(2)}px)`;
      m.el.style.opacity = (m.base * tw).toFixed(3);
    }
    // ---- real app layers
    showFlow(layers.parchment, t, {
      fly: TL.pFly, open: TL.pOpen, hold: TL.pHold, close: TL.pClose,
    });
    showFlow(layers.signal, t, {
      fly: TL.sFly, open: TL.sOpen, hold: TL.sHold, close: TL.sClose,
    });
    showFlow(layers.feather, t, {
      fly: TL.fFly, open: TL.fOpen, hold: TL.fHold, close: TL.fClose,
    });

    // ---- finale scrim & glow (dims the desktop behind the brand lockup)
    const lockO = envelope(t, TL.lockIn[0], TL.lockIn[1], TL.lockOut[0], TL.lockOut[1]);
    els.scrim.style.opacity = lockO.toFixed(3);
    els.glock.style.opacity = (0.95 * lockO).toFixed(3);

    // ---- tray lamp lights while letters are on screen
    const lamp = Math.max(
      envelope(t, TL.pFly[0], TL.pFly[0] + 0.2, TL.pClose[1] - 0.45, TL.pClose[1]),
      envelope(t, TL.sFly[0], TL.sFly[0] + 0.2, TL.sClose[1] - 0.25, TL.sClose[1]),
      envelope(t, TL.fFly[0], TL.fFly[0] + 0.2, TL.fClose[1] - 0.25, TL.fClose[1]),
    );
    els.trayDot.style.opacity = lamp.toFixed(3);

    // ---- captions
    const c1 = captionWindow(t, 0.55, 0.85, 1.98, 2.28);
    setFade(els.capA1, c1.o, 9 * (1 - c1.settle));
    const c2 = captionWindow(t, 3.28, 3.58, 4.34, 4.62);
    setFade(els.capA2, c2.o, 9 * (1 - c2.settle));
    const cb = captionWindow(t, 8.18, 8.52, 9.28, 9.66);
    setFade(els.capB, cb.o, 10 * (1 - cb.settle));

    // ---- finale lockup
    // brand text clears before the scrim lifts, so the desktop never shows through the title
    const li = captionWindow(t, TL.lockIn[0], TL.lockIn[1], TL.lockOut[0] - 0.1, TL.lockOut[1] - 0.18);
    setFade(els.lockup, li.o, 14 * (1 - li.settle));
    els.lockup.style.transform += ` scale(${(0.985 + 0.015 * li.settle).toFixed(4)})`;
    els.lockup.style.transformOrigin = '600px 320px';

    // ---- cursor & clicks
    const cur = cursorState(t);
    if (cur) {
      els.cursor.style.display = 'block';
      els.cursor.style.opacity = cur.o.toFixed(3);
      els.cursor.style.transform = `translate(${cur.x.toFixed(2)}px, ${cur.y.toFixed(2)}px) scale(${cur.press ? 0.86 : 1})`;
    } else {
      els.cursor.style.display = 'none';
    }
    setRipple(els.click1, t, 2.4, POINTER.seal.x, POINTER.seal.y);
    setRipple(els.click2, t, 4.56, POINTER.fold.x, POINTER.fold.y);
  }

  window.__seek = seek;
  seek(0);
})();

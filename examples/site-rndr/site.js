// Draws the landing page with rndr over its own HTML.
//
// `start()` resolves to true once rndr's first frames are on screen. Until
// then, and whenever it resolves to false, the HTML page is the page, and the
// caller hydrates it as usual. rndr steps in only when motion is welcome and
// the browser has a graphics backend.
//
// While rndr draws, the HTML stays in the document at zero opacity, so search
// engines and screen readers still have it. The browser keeps scrolling: the
// canvas is fixed and follows. Reaching for the text, with Tab, find in page
// or a screen reader, brings the HTML back for the rest of the visit.

const params = new URLSearchParams(location.search);
const HOLD = Number(params.get("hold") ?? 3800);
const TIMEOUT = 20000;
// Widths whose text sizes are rasterised as well as the window's own, one in
// each range between the page's breakpoints.
const WIDTHS = [390, 680, 900, 1280];

export const state = (window.site = { backend: "html", error: null, app: null });

// WebGPU has its own build, without the WebGL2 one's extra megabyte. A machine
// that would draw without a graphics card, about a frame a second, gets
// neither, unless `?backend=` asks for one.
async function backend() {
  const asked = params.get("backend");
  if (asked !== "webgl" && navigator.gpu) {
    const adapter = await navigator.gpu.requestAdapter().catch(() => null);
    if (adapter && (asked || !(adapter.info?.isFallbackAdapter ?? adapter.isFallbackAdapter))) return "webgpu";
  }
  const gl = document.createElement("canvas").getContext("webgl2", { failIfMajorPerformanceCaveat: !asked });
  if (!gl) return null;
  // Not every browser counts its software renderer as a caveat.
  const name = gl.getExtension("WEBGL_debug_renderer_info");
  const renderer = String(gl.getParameter(name ? name.UNMASKED_RENDERER_WEBGL : gl.RENDERER));
  return !asked && /swiftshader|llvmpipe|softpipe|software|basic render/i.test(renderer) ? null : "webgl";
}

function font({ mono, italic, weight }, size) {
  const family = mono
    ? '"IBM Plex Mono", ui-monospace, monospace'
    : '"IBM Plex Sans", Inter, system-ui, sans-serif';
  return `${italic ? "italic " : ""}${weight} ${size}px ${family}`;
}

// One coverage atlas for every face asked for, at the screen's own pixels.
export async function rasterise(asks, dpr) {
  await Promise.all(asks.map(({ face, chars }) => document.fonts.load(font(face, 16), chars)));
  const canvas = document.createElement("canvas");
  const g = canvas.getContext("2d", { willReadFrequently: true });
  const width = 2048;
  const pad = 1;
  let [x, y, row] = [4, 0, 4];
  const faces = asks.map(({ face, chars, pairs }) => {
    const size = face.size / 100;
    const css = font(face, size * dpr);
    g.font = css;
    g.fontKerning = "none";
    const m = g.measureText("Hg");
    const glyphs = [...chars].map((ch) => {
      const t = g.measureText(ch);
      const left = Math.floor(-t.actualBoundingBoxLeft) - pad;
      const top = Math.floor(-t.actualBoundingBoxAscent) - pad;
      const w = Math.ceil(t.actualBoundingBoxRight) + pad - left;
      const h = Math.ceil(t.actualBoundingBoxDescent) + pad - top;
      const blank = ch.trim() === "";
      if (!blank && x + w > width) [x, y, row] = [0, y + row, 0];
      const glyph = { ch, advance: t.width, left, top, w: blank ? 0 : w, h: blank ? 0 : h, x, y };
      if (!blank) [x, row] = [x + w, Math.max(row, h)];
      return glyph;
    });
    g.fontKerning = "normal";
    const advance = new Map(glyphs.map((glyph) => [glyph.ch, glyph.advance]));
    const kerns = pairs.flatMap((pair) => {
      const [a, b] = [...pair];
      const kern = g.measureText(pair).width - advance.get(a) - advance.get(b);
      return Math.abs(kern) > 0.01 ? [[a, b, kern / dpr]] : [];
    });
    return { face, css, ascent: m.fontBoundingBoxAscent / dpr, descent: m.fontBoundingBoxDescent / dpr, glyphs, kerns };
  });
  const height = y + row;
  canvas.width = width;
  canvas.height = height;
  g.fillStyle = "#fff";
  g.fillRect(0, 0, 4, 4);
  g.fontKerning = "none";
  for (const { css, glyphs } of faces) {
    g.font = css;
    for (const { ch, w, x, y, left, top } of glyphs) if (w) g.fillText(ch, x - left, y - top);
  }
  const { data } = g.getImageData(0, 0, width, height);
  const coverage = new Uint8Array(width * height);
  for (let i = 0; i < coverage.length; i++) coverage[i] = data[i * 4 + 3];
  const sheet = {
    width,
    height,
    solid: [1 / width, 1 / height, 3 / width, 3 / height],
    faces: faces.map(({ face, ascent, descent, glyphs, kerns }) => ({
      face,
      ascent,
      descent,
      kerns,
      glyphs: glyphs.map(({ ch, advance, left, top, w, h, x, y }) => ({
        ch,
        advance: advance / dpr,
        left: left / dpr,
        top: top / dpr,
        w: w / dpr,
        h: h / dpr,
        uv: [x / width, y / height, (x + w) / width, (y + h) / height],
      })),
    })),
  };
  return { sheet, coverage };
}

const STYLE = `
#rndr { position: fixed !important; inset: 0; width: 100vw !important; height: 100lvh !important; outline: none; touch-action: pan-y !important; z-index: 1; }
html[data-rndr] body { height: var(--rndr-height); overflow-x: hidden; }
html[data-rndr] #gr-root { position: absolute; inset: 0; overflow: hidden; opacity: 0; pointer-events: none; }
`;

// `settled` says whether the reader has already started to use the HTML.
export async function start(settled = () => false) {
  if (params.has("html") || matchMedia("(prefers-reduced-motion: reduce)").matches) return false;
  let canvas = null;
  let style = null;
  try {
    const kind = await backend();
    if (!kind) return false;
    const app = await import(kind === "webgpu" ? "./pkg/site_rndr.js" : "./pkg/webgl/site_rndr.js");
    await app.default();
    const asks = JSON.parse(app.asks(new Float32Array([innerWidth, ...WIDTHS]), innerHeight));
    const { sheet, coverage } = await rasterise(asks, devicePixelRatio || 1);
    style = Object.assign(document.createElement("style"), { textContent: STYLE });
    document.head.append(style);
    if (settled()) throw new Error("the page is in use");
    canvas = Object.assign(document.createElement("canvas"), { id: "rndr" });
    canvas.setAttribute("aria-hidden", "true");
    canvas.inert = true;
    document.body.append(canvas);
    app.scroll_to(scrollY);
    app.start(JSON.stringify(sheet), coverage, location.origin);
    // The device arrives later. Until a frame is on the canvas the HTML shows.
    const deadline = performance.now() + TIMEOUT;
    while (app.paints() < 2) {
      if (performance.now() > deadline) throw new Error("no frame painted");
      await new Promise((done) => setTimeout(done, 50));
    }
    if (settled()) throw new Error("the page is in use");
    canvas.inert = false;
    canvas.tabIndex = -1;
    Object.assign(state, { backend: kind, app });
    run(app, canvas, style);
    return true;
  } catch (error) {
    state.error = String(error);
    canvas?.remove();
    style?.remove();
    console.warn("site: staying with HTML:", error);
    return false;
  }
}

// Set by the page: hydrates the HTML when it takes over again.
export const hooks = { html: () => {} };

function run(app, canvas, style) {
  const root = document.documentElement;
  const off = new AbortController();
  const on = (target, type, listener, options = {}) =>
    target.addEventListener(type, listener, { signal: off.signal, ...options });

  // Uncover the HTML only after the blinds have opened over it.
  const covered = setTimeout(() => (root.dataset.rndr = ""), 900);
  const fit = () => root.style.setProperty("--rndr-height", `${app.height()}px`);
  fit();
  const fitting = setInterval(fit, 250);
  on(window, "scroll", () => app.scroll_to(scrollY), { passive: true });
  // rndr would scroll by itself and cancel the browser's.
  on(window, "wheel", (event) => event.stopImmediatePropagation(), { capture: true, passive: true });

  const html = () => {
    off.abort();
    clearTimeout(covered);
    clearInterval(fitting);
    clearInterval(turning);
    delete root.dataset.rndr;
    canvas.style.display = "none";
    style.disabled = true;
    state.backend = "html";
    hooks.html();
  };
  state.html = html;
  // There is nothing to type into, and winit cancels every key it sees: the
  // page's own keys (space, arrows, reload) have to stay the browser's.
  for (const type of ["keydown", "keyup"]) {
    on(window, type, (event) => {
      event.stopImmediatePropagation();
      const find = (event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "f";
      if (type === "keydown" && (event.key === "Tab" || find)) html();
    }, { capture: true });
  }
  on(document.getElementById("gr-root"), "focusin", html);
  on(canvas, "webglcontextlost", html);

  // The frame that sees the click also queues the link.
  on(window, "pointerup", (event) => {
    const fresh = event.ctrlKey || event.metaKey || event.button === 1;
    const until = performance.now() + 500;
    const poll = () => {
      const link = app.take_link();
      if (!link) return performance.now() < until && requestAnimationFrame(poll);
      if (fresh) open(link, "_blank", "noopener");
      else location.assign(link);
    };
    poll();
  }, { capture: true });

  const turning = setInterval(() => {
    if (!document.hidden && !params.has("paused")) app.next_syntax();
  }, HOLD);
}

// Upgrades the static snippets to rndr's split-flap board.
//
// The page is complete without this file: the first snippet is plain HTML.
// The board only starts when motion is welcome and a graphics backend exists,
// and any failure on the way leaves the HTML as it was.

const stage = document.getElementById("stage");
const from = document.getElementById("from");
const toggle = document.getElementById("toggle");
const scenes = [...stage.querySelectorAll("pre")];
const params = new URLSearchParams(location.search);
const HOLD = Number(params.get("hold") ?? 3800);
const state = (window.hero = { backend: "html", error: null, at: 0 });

function label(at) {
  from.textContent = scenes[at].dataset.from;
}

// WebGPU has its own, much smaller build.
async function build() {
  if (params.get("backend") !== "webgl" && navigator.gpu) {
    if (await navigator.gpu.requestAdapter().catch(() => null)) return "webgpu";
  }
  return document.createElement("canvas").getContext("webgl2") ? "webgl" : null;
}

// Characters and their colours, row by row, from the markup itself.
function read(pre) {
  const rows = [[]];
  const walk = document.createTreeWalker(pre, NodeFilter.SHOW_TEXT);
  for (let node; (node = walk.nextNode()); ) {
    const color = getComputedStyle(node.parentElement).color;
    for (const ch of node.data) {
      if (ch === "\n") rows.push([]);
      else rows.at(-1).push(ch === " " ? " " : `${ch}${color}`);
    }
  }
  while (rows.length && !rows.at(-1).length) rows.pop();
  return rows;
}

// Opaque tiles in the page's own code font: at rest, on a card, and a shade.
function tiles(keys, px, font, baseline, panel) {
  const count = keys.length * 2 + 1;
  const across = Math.min(count, Math.floor(2048 / px[0]));
  const canvas = document.createElement("canvas");
  canvas.width = across * px[0];
  canvas.height = Math.ceil(count / across) * px[1];
  const g = canvas.getContext("2d", { willReadFrequently: true });
  g.font = font;
  g.textAlign = "center";
  g.fillStyle = panel;
  g.fillRect(0, 0, canvas.width, canvas.height);
  const at = (i) => [(i % across) * px[0], Math.floor(i / across) * px[1]];
  keys.forEach((key, i) => {
    for (const card of [0, 1]) {
      const [x, y] = at(i + card * keys.length);
      if (card) {
        g.fillStyle = "#292723";
        g.fillRect(x + 1, y + 1, px[0] - 2, px[1] - 2);
      }
      if (key !== " ") {
        g.save();
        g.beginPath();
        g.rect(x, y, px[0], px[1]);
        g.clip();
        g.fillStyle = key.slice(1);
        g.fillText(key[0], x + px[0] / 2, y + baseline);
        g.restore();
      }
      if (card) {
        g.fillStyle = panel;
        g.fillRect(x, y + Math.floor(px[1] / 2), px[0], 1);
      }
    }
  });
  const [x, y] = at(count - 1);
  g.fillStyle = "#000";
  g.fillRect(x, y, ...px);
  const { data } = g.getImageData(0, 0, canvas.width, canvas.height);
  return { data, across, width: canvas.width, height: canvas.height };
}

async function start() {
  const kind = await build();
  if (!kind) return;
  await document.fonts.ready;

  const first = scenes[0];
  const css = getComputedStyle(first);
  const dpr = devicePixelRatio || 1;
  const size = parseFloat(css.fontSize);
  const probe = document.createElement("canvas").getContext("2d");
  probe.font = `${size * dpr}px ${css.fontFamily}`;
  const m = probe.measureText("M");
  // Whole device pixels to a cell keeps tiles sharp. The HTML takes the same
  // measure, so the canvas lies exactly over the text it stands in for.
  const px = [Math.round(m.width), Math.round(parseFloat(css.lineHeight) * dpr)];
  const cell = px.map((v) => v / dpr);
  const ascent = m.fontBoundingBoxAscent;
  const baseline = Math.round((px[1] - (ascent + m.fontBoundingBoxDescent)) / 2 + ascent);

  const grids = scenes.map(read);
  const columns = Math.max(...grids.flat().map((row) => row.length));
  const rows = Math.max(...grids.map((grid) => grid.length));
  const keys = [" ", ...new Set(grids.flat(2).filter((key) => key !== " "))];
  const index = new Map(keys.map((key, i) => [key, i]));
  const cells = new Uint32Array(grids.length * rows * columns);
  grids.forEach((grid, s) =>
    grid.forEach((row, r) =>
      row.forEach((key, c) => (cells[(s * rows + r) * columns + c] = index.get(key))),
    ),
  );
  const panel = getComputedStyle(stage.parentElement).backgroundColor;
  const atlas = tiles(keys, px, probe.font, baseline, panel);

  const board = await import(kind === "webgpu" ? "./pkg/site_hero.js" : "./pkg/webgl/site_hero.js");
  await board.default();
  for (const pre of scenes) {
    pre.style.letterSpacing = `${cell[0] - m.width / dpr}px`;
    pre.style.lineHeight = `${cell[1]}px`;
  }
  stage.style.height = `${rows * cell[1]}px`;
  const canvas = document.createElement("canvas");
  canvas.id = "rndr";
  canvas.setAttribute("aria-hidden", "true");
  stage.append(canvas);
  const ok = board.start(
    atlas.data, atlas.width, atlas.height, atlas.across, keys.length,
    ...px, ...cell, columns, rows, cells,
  );
  if (!ok) throw new Error("the board refused its scenes");

  // The device arrives later. Until a frame is on the canvas the HTML shows.
  const deadline = performance.now() + 15000;
  while (board.paints() < 2) {
    if (performance.now() > deadline) throw new Error("no frame painted");
    await new Promise((done) => setTimeout(done, 50));
  }
  canvas.tabIndex = -1;
  stage.classList.add("live");
  Object.assign(state, { backend: kind, board, cells: rows * columns });
  run(board);
}

function run(board) {
  let visible = true;
  let paused = params.has("paused");
  const go = (at) => {
    scenes.forEach((pre, i) => (pre.hidden = i !== at));
    state.at = at;
    label(at);
    board.show(at);
  };
  state.go = go;
  new IntersectionObserver(([entry]) => (visible = entry.isIntersecting)).observe(stage);
  toggle.hidden = false;
  toggle.onclick = () => {
    paused = !paused;
    toggle.textContent = paused ? "play" : "pause";
  };
  setInterval(() => {
    if (!paused && visible && !document.hidden) go((state.at + 1) % scenes.length);
  }, HOLD);
}

label(0);
if (!matchMedia("(prefers-reduced-motion: reduce)").matches && !params.has("html")) {
  start().catch((error) => {
    state.error = String(error);
    document.getElementById("rndr")?.remove();
    console.warn("hero: staying with HTML:", error);
  });
}

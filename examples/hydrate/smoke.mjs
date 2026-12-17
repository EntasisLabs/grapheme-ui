// Hydrated click. The first check runs the same patch pipeline as the browser
// with no document. The second check loads the static page in jsdom, attaches
// the wasm session, and clicks Increment.
import { readFileSync } from "node:fs";
import { JSDOM } from "jsdom";
import {
  hydrate_in,
  hydrated_counter_label,
} from "../../target/hydrate-web-node/hydrate_web.js";

const expected = "Count: 1 (doubled: 2)";
const label = hydrated_counter_label();
if (label !== expected) {
  console.error(
    `hydrated_counter_label: ${JSON.stringify(label)}, expected ${JSON.stringify(expected)}`,
  );
  process.exit(1);
}

const html = readFileSync(new URL("./index.html", import.meta.url), "utf8");
const dom = new JSDOM(html);
const document = dom.window.document;
const source = document.getElementById("gr-program").textContent;
hydrate_in(document, source);

const root = document.getElementById("gr-root");
if (root.getAttribute("data-gr-hydrate") !== "done") {
  console.error(
    `data-gr-hydrate: ${root.getAttribute("data-gr-hydrate")} error=${root.getAttribute("data-gr-error")}`,
  );
  process.exit(1);
}

const button = document.querySelector('[data-gr-target-click="Increment"]');
button.click();
const text = document.querySelector('[data-gr-key="CounterView/value"]').textContent;
if (text !== expected) {
  console.error(
    `hydrated click: ${JSON.stringify(text)}, expected ${JSON.stringify(expected)} error=${root.getAttribute("data-gr-error")}`,
  );
  process.exit(1);
}
if (root.getAttribute("data-gr-hydrate") !== "done") {
  console.error("hydrate flag changed after the click");
  process.exit(1);
}
console.log(text);

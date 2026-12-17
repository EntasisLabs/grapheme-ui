// Headless wasm check. `wasm-bindgen --target nodejs` writes the module that
// this imports. It mounts CounterApp and invokes Increment, and it checks
// that startup rejects when Node has no graphics adapter. No canvas, no GPU.
import { canvas_startup, mounted_counter_label } from "../../target/counter-web-node/counter_web.js";

const label = mounted_counter_label();
const expected = "Count: 1 (doubled: 2)";
if (label !== expected) {
  console.error(`mounted_counter_label: ${JSON.stringify(label)}, expected ${JSON.stringify(expected)}`);
  process.exit(1);
}
console.log(label);

// Node has no window and no WebGPU adapter. Startup must reject with the
// typed error instead of throwing from inside rndr.
try {
  const kind = await canvas_startup();
  console.error(`canvas_startup resolved ${JSON.stringify(kind)}; expected a rejection`);
  process.exit(1);
} catch (err) {
  const message = String(err);
  if (!message.includes("no graphics adapter")) {
    console.error(`canvas_startup: ${message}`);
    process.exit(1);
  }
  console.log(message);
}

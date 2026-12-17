// Headless wasm check. `wasm-bindgen --target nodejs` writes the module that
// this imports. It mounts CounterApp and invokes Increment. No canvas, no GPU.
import { mounted_counter_label } from "../../target/counter-web-node/counter_web.js";

const label = mounted_counter_label();
const expected = "Count: 1 (doubled: 2)";
if (label !== expected) {
  console.error(`mounted_counter_label: ${JSON.stringify(label)}, expected ${JSON.stringify(expected)}`);
  process.exit(1);
}
console.log(label);

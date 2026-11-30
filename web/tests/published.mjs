import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dispatch, finish_monitor, finish_releases, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const [id, file] = process.argv.slice(2);
const payload = new Uint8Array(readFileSync(file));
if (id === "fed-monetary-policy") {
  const result = JSON.parse(finish_releases("null", payload, true));
  assert.ok(result.added > 0, "The source contained no verified releases.");
  assert.ok(result.hosted_retrieved_at);
} else {
  const prepared = JSON.parse(dispatch(JSON.stringify({ action: "monitor", operation: "prepare", id, scheduled: false })));
  const { history, started, window } = prepared;
  const { view } = JSON.parse(finish_monitor(JSON.stringify({ history, started, window }), payload));
  assert.equal(view.latest_refresh.health, "available", view.latest_refresh.detail);
  assert.ok(view.observations.some(({ response }) => response.hosted_retrieved_at), "No verified source evidence.");
}
console.log("Verified public source copy", id);

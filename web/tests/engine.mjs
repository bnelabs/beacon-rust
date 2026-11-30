import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { dispatch, initSync, render_report } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const run = (request) => JSON.parse(dispatch(JSON.stringify(request)));
const file = (name) => readFileSync(new URL("../../examples/bis-march-2023/" + name, import.meta.url), "utf8");

test("the real BIS case reuses the certified input and replays exactly", () => {
  const baseline = run({ action: "study", funding_freeze: false });
  const stress = run({ action: "study", funding_freeze: true });
  assert.equal(baseline.inputs.network.data.liabilities.length, 90);
  assert.equal(baseline.result.total_nominal, 1_538_519_738_000);
  assert.equal(baseline.result.total_shortfall, 0);
  assert.deepEqual(baseline.certificate, stress.certificate);
  assert.equal(stress.result.institutions.filter((item) => item.defaulted).length, 8);
  assert.ok(Math.abs(stress.result.total_shortfall - 154_716_190_469.91418) < 0.01);
  assert.ok(stress.result.residual_max_abs < 0.001);
  assert.deepEqual(run({ action: "replay", result: stress }), stress);
  const csv = run({ action: "csv", result: stress }).csv;
  assert.ok(csv.includes(stress.certificate.input_digest));
  assert.equal(csv.trim().split("\n").length, 11);
  const pdf = render_report("pdf", JSON.stringify(stress));
  const workbook = render_report("xlsx", JSON.stringify(stress));
  assert.equal(Buffer.from(pdf.subarray(0, 4)).toString(), "%PDF");
  assert.equal(Buffer.from(workbook.subarray(0, 2)).toString(), "PK");
});

test("an import keeps exact local receipt semantics and makes portable backups", () => {
  const request = { action: "import", manifest: file("manifest.json"), observations: file("observations.csv"), exposures: file("exposures.csv") };
  const first = run(request);
  assert.equal(first.summary.inserted_network_editions, 1);
  assert.equal(run({ ...request, previous: first.dataset }).summary.already_present, 2);
  assert.equal(run({ action: "inspect", dataset: first.dataset, cutoff: "2023-03-31" }).inputs.network, null);
  const archive = run({ action: "backup", state: { datasets: [first.dataset], monitoring: [] } });
  assert.deepEqual(run({ action: "verify_backup", archive }), archive);
  archive.content_sha256 = "0".repeat(64);
  assert.throws(() => run({ action: "verify_backup", archive }), /digest/);
});

test("the calculation reports and model inventory use the shared Rust routines", () => {
  for (const kind of ["priority", "forced_sales", "funding", "regulatory", "estimated_links", "price_fit"]) {
    const report = run({ action: "scenario", kind });
    assert.deepEqual(run({ action: "replay_scenario", kind, report }), report);
  }
  assert.equal(run({ action: "models", id: "price-impact" }).id, "price-impact");
});

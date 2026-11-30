import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { dispatch, finish_monitor, import_archive, initSync, render_report } from "../../dist/site/pkg/beacon_wasm.js";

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
    const { input, settings } = run({ action: "scenario_template", kind });
    const report = run({ action: "scenario", kind });
    assert.deepEqual(run({ action: "scenario", kind, input, settings }), report);
    assert.deepEqual(run({ action: "replay_scenario", kind, report }), report);
    if (kind === "priority") {
      settings.max_iterations = 1;
      input.title = "Custom payment priority";
      const changed = run({ action: "scenario", kind, input, settings });
      assert.equal(changed.inputs.title, input.title);
      assert.equal(changed.settings.max_iterations, 1);
      assert.notEqual(changed.scenario_digest, report.scenario_digest);
    }
    if (kind === "price_fit") assert.equal(run({ action: "check_price_fit", report }).usable, true);
  }
  assert.equal(run({ action: "models", id: "price-impact" }).id, "price-impact");
});

test("monitoring certifies exact provider bytes and stores a scheduled alert", () => {
  const call = (operation, args = {}) => run({ action: "monitor", operation, ...args });
  const id = "nyfed-sofr";
  assert.equal(call("list").filter((feed) => feed.direct).length, 8);
  const cpi = call("prepare", { id: "bls-cpi", scheduled: false });
  assert.ok(cpi.request.url.endsWith("CUUR0000SA0"));
  assert.equal(Number(cpi.window.through.slice(0, 4)) - Number(cpi.window.from.slice(0, 4)), 2);
  const { history } = call("configure", {
    id, interval: 2, threshold: { direction: "at_or_above", amount: 3 },
  });
  const { started, window, ticket, history: claimed } = call("prepare", { id, history, scheduled: true });
  const source = new Uint8Array(Buffer.from(JSON.stringify({
    refRates: [{ effectiveDate: window.through, type: "SOFR", percentRate: 3.13 }],
  })));
  const { history: saved, view } = JSON.parse(finish_monitor(JSON.stringify({ started, window, ticket, history: claimed }), source));
  assert.equal(view.observations[0].observation.value, 3.13);
  assert.equal(view.alerts.length, 1);
  assert.equal(call("prepare", { id, history: saved, scheduled: true }), null);
  assert.deepEqual(call("inspect", { id, history: saved }).alerts, view.alerts);
  assert.throws(() => call("prepare", { id: "boe-bank-rate", scheduled: false }), /requires an approved connection/);
});

test("saved jobs keep exact inputs and fence results from canceled attempts", () => {
  const { dataset } = run({ action: "import", manifest: file("manifest.json"), observations: file("observations.csv"), exposures: file("exposures.csv") });
  const cutoff = new Date().toISOString().slice(0, 10);
  const call = (operation, args) => run({ action: "queue", operation, ...args });
  const { job } = call("add", { entries: [], dataset, cutoff });
  assert.equal(call("add", { entries: [job.entry], dataset, cutoff }).existing, job.entry.id);
  const running = call("start", { job });
  const ended = call("cancel", { job: running });
  const result = call("calculate", { request: running.request });
  const late = call("finish", { job: ended, started: running.entry.state.started_at, result });
  assert.equal(late, null);
  const retry = call("retry", { entries: [ended.entry], original: ended }).job;
  assert.equal(retry.entry.retry_of, ended.entry.id);
  const current = call("start", { job: retry });
  const completed = call("finish", { job: current, started: current.entry.state.started_at, result });
  assert.equal(completed.entry.state.status, "completed");
  const archive = run({ action: "backup", state: { datasets: [dataset], monitoring: [], clearing_jobs: [ended, completed] } });
  assert.equal(run({ action: "verify_backup", archive }).state.clearing_jobs.length, 2);
});

test("the browser imports portable snapshots, exposures and job attachments", () => {
  const read = (kind, name) => readFileSync(new URL("../../fixtures/legacy-" + kind + "/" + name, import.meta.url));
  const expected = [["snapshot", "panel.csv", "legacy"], ["exposure", "matrix.csv", "legacy_exposures"], ["job", "summary.json", "legacy_jobs"]];
  const state = { datasets: [], monitoring: [] };
  for (const [kind, name, slot] of expected) {
    const manifest = read(kind, "export.json").toString();
    const { entry, slot: actual } = JSON.parse(import_archive(kind, manifest, [[name, new Uint8Array(read(kind, name))]]));
    assert.equal(actual, slot);
    const portable = JSON.parse(manifest);
    const original = { snapshot: portable.snapshot, exposure: portable.manifest, job: portable.job }[kind];
    const options = { original: true, unit: portable.unit, instance: portable.instance };
    if (kind === "snapshot") {
      options.mappings = JSON.stringify({ [portable.files[0].code]: portable.files[0].csv.mapping });
      original.files[portable.files[0].code] = "/old-workspace/" + name;
    }
    const opened = JSON.parse(import_archive(kind, JSON.stringify(original), [[name, new Uint8Array(read(kind, name))]], JSON.stringify(options)));
    assert.equal(opened.entry.import_sha256, entry.import_sha256);
    assert.equal(opened.slot, slot);
    state[slot] = [entry];
    assert.throws(() => import_archive(kind, manifest, []), /Choose the related file/);
  }
  const saved = run({ action: "backup", state });
  assert.deepEqual(run({ action: "verify_backup", archive: saved }).state, saved.state);
});

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { backtest_pcpi, dispatch, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const windows = {
  calibration_from: "2019-01-01", calibration_through: "2021-12-01",
  evaluation_from: "2022-01-01", evaluation_through: "2024-12-01",
};
const started = performance.now();
const report = JSON.parse(backtest_pcpi(JSON.stringify(windows), new Uint8Array(readFileSync(process.argv[2]))));
const elapsed_ms = Math.round(performance.now() - started);
assert.equal(report.input.series.series_key, "RTDSM.PCPI");
assert.equal(report.input.source_sha256, "fb53489950fd362a4f23174d3ccd338c29552cf31f978608ed81997656032f79");
assert.equal(report.calibration_cases.length, 36);
assert.equal(report.evaluation_cases.length, 36);
assert.ok(report.metrics.every((metric) => Number.isFinite(metric.mean_absolute_error)));
assert.deepEqual(JSON.parse(dispatch(JSON.stringify({ action: "replay_forecast", report }))), report);
console.log(JSON.stringify({
  source_sha256: report.input.source_sha256, comparison_sha256: report.input_sha256,
  calibration_months: report.calibration_cases.length, later_months: report.evaluation_cases.length,
  exclusions: report.exclusions, metrics: report.metrics, elapsed_ms,
}, null, 2));

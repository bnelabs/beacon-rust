import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const directory = process.argv[2];
const sources = [
  ["ofr-repo-overnight-open", "REPO-DVP_OV_OO-P", 1258.27875041969],
  ["ofr-repo-over-30d", "REPO-DVP_OV_G30-P", 235.24007826112],
  ["ofr-repo-overnight-open-final", "REPO-DVP_OV_OO-F", 1258.27875041969],
  ["ofr-repo-over-30d-final", "REPO-DVP_OV_G30-F", 235.24007826112],
];
const summary = [];
for (const [id, mnemonic, marchBalance] of sources) {
  const original = readFileSync(join(directory, id + "-source.json"));
  const series = JSON.parse(original)[mnemonic];
  const [view] = JSON.parse(readFileSync(join(directory, id + "-view.json"), "utf8"));
  const receipt = view.observations[0].response;
  const { from, through } = receipt.request_window;
  const rows = new Map(series.timeseries.aggregation);
  for (const [day, amount] of series.timeseries.disclosure_edits) {
    assert.equal(amount, null);
    if (day >= from && day <= through) rows.set(day, null);
  }
  const checksum = createHash("sha256").update(original).digest("hex");
  assert.equal(view.contract.series_key, mnemonic);
  assert.equal(view.contract.unit, "usd_billions");
  assert.equal(view.observations.length, rows.size);
  for (const { observation, first_seen_at, certified_at, response } of view.observations) {
    assert.ok(rows.has(observation.period));
    const dollars = rows.get(observation.period);
    if (dollars == null) assert.equal(observation.value, null);
    else assert.ok(Math.abs(observation.value - dollars / 1e9) <= 1e-9, observation.period);
    assert.equal(observation.series_key, mnemonic);
    assert.equal(observation.unit, "usd_billions");
    assert.equal(observation.published_at, null);
    assert.equal(observation.revision, 1);
    assert.ok(Date.parse(first_seen_at) <= Date.parse(certified_at));
    assert.ok(Date.parse(certified_at) <= Date.parse(view.cutoff));
    assert.equal(response.response_sha256, checksum);
    rows.delete(observation.period);
  }
  assert.equal(rows.size, 0);
  assert.ok(Math.abs(view.observations.find(({ observation }) => observation.period === "2023-03-17")
    .observation.value - marchBalance) < 0.00001);
  summary.push({
    id,
    mnemonic,
    observations: view.observations.length,
    unavailable: view.observations.filter(({ observation }) => observation.value == null).length,
    first_period: view.observations[0].observation.period,
    latest_period: view.latest_available_period,
    known_at: view.cutoff,
    response_sha256: checksum,
  });
}
console.log(JSON.stringify(summary, null, 2));

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { setTimeout as delay } from "node:timers/promises";
import { dispatch, finish_monitor, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const id = "nyfed-overnight-rrp";
const call = (operation, args = {}) => JSON.parse(dispatch(JSON.stringify({ action: "monitor", id, operation, ...args })));
const initial = call("prepare", { scheduled: false });
assert.equal(initial.request.url, "https://markets.newyorkfed.org/api/rp/results/search.json");
assert.ok(initial.request.parameters.startDate < initial.request.parameters.endDate);
const checks = [
  {
    from: "2026-11-25", through: "2026-11-30",
    expected: [["2026-11-25", 0.3], ["2026-11-27", 0.35], ["2026-11-30", 0.242]],
  },
  {
    from: "2020-03-16", through: "2020-03-23",
    expected: [["2020-03-16", 1.425], ["2020-03-17", 5.7], ["2020-03-18", 0.477],
      ["2020-03-19", 1.195], ["2020-03-20", 12.203], ["2020-03-23", 26.944]],
  },
];
const results = [];
for (const { from, through, expected } of checks) {
  const window = { from, through };
  const url = new URL(initial.request.url);
  url.search = new URLSearchParams({ startDate: from, endDate: through });
  const body = execFileSync("curl", ["--fail", "--silent", "--show-error", "--max-time", "15",
    "--max-filesize", "524288", "--header", "Accept: application/json", url.href], { maxBuffer: 524288 });
  const operations = JSON.parse(body).repo.operations;
  assert.ok(operations.some(({ operationType }) => operationType === "Repo"));
  const sum = new Map();
  for (const operation of operations) {
    if (operation.operationType !== "Reverse Repo" || operation.term !== "Overnight") continue;
    assert.equal(operation.auctionStatus, "Results");
    const accepted = operation.details.filter(({ securityType }) => securityType === "Treasury")
      .reduce((amount, { amtAccepted }) => amount + amtAccepted, 0);
    sum.set(operation.operationDate, (sum.get(operation.operationDate) ?? 0) + accepted);
  }
  assert.deepEqual([...sum].sort().map(([date, dollars]) => [date, dollars / 1e9]), expected);
  const prepared = call("prepare", { scheduled: false });
  const finish = (history, started) => JSON.parse(finish_monitor(JSON.stringify({ history, started, window }), body));
  const checked = finish(prepared.history, prepared.started);
  assert.equal(checked.view.latest_refresh.health, "available", checked.view.latest_refresh.detail);
  assert.deepEqual(checked.view.observations.map(({ observation }) => [observation.period, observation.value]), expected);
  const receipt = createHash("sha256").update(body).digest("hex");
  assert.ok(checked.view.observations.every(({ observation, response }) =>
    observation.published_at === null && observation.unit === "usd_billions" && response.response_sha256 === receipt));
  await delay(10);
  const repeated = finish(checked.history, new Date().toISOString());
  assert.deepEqual(repeated.view.observations, checked.view.observations);
  const archived = JSON.parse(JSON.stringify(repeated.history));
  const reopened = call("inspect", { history: archived });
  assert.deepEqual(reopened.observations, checked.view.observations);
  assert.equal(call("inspect", { history: archived, cutoff: through }).observations.length, 0);
  results.push({ window, source: url.href, source_sha256: receipt, input_sha256: reopened.input_digest,
    provider_operations: operations.length, periods: expected });
}
console.log(JSON.stringify({
  source: "© 2026 Federal Reserve Bank of New York. Content from the New York Fed subject to the Terms of Use at newyorkfed.org.",
  terms: "https://www.newyorkfed.org/privacy/termsofuse",
  transformation: "Total eligible Treasury awards by date and convert US dollars to billions",
  results,
}, null, 2));

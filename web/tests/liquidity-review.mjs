import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { collect_liquidity, dispatch, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const run = (request) => JSON.parse(dispatch(JSON.stringify(request)));
const selection = { from: "2018-04-03", through: "2024-12-31", markets: ["us", "euro_area"] };
const requests = run({ action: "liquidity_plan", selection });
const batches = requests.map(({ part, url, accept, max_bytes }) => {
  try {
    const response = execFileSync("curl", [
      "--fail", "--silent", "--show-error", "--retry", "1", "--max-time", "18",
      "--max-filesize", String(max_bytes), "--header", "Accept: " + accept, url,
    ], { maxBuffer: max_bytes });
    return JSON.parse(collect_liquidity(JSON.stringify(part), response));
  } catch (error) {
    throw new Error(part.source + " " + part.from + " to " + part.through + ". " + String(error?.stderr || error?.message || error), { cause: error });
  }
});
const report = run({ action: "fit_liquidity", input: { selection, batches } });
assert.deepEqual(run({ action: "replay_liquidity", report }), report);
const [us, euro] = report.markets;
assert.equal(us.market, "us");
assert.equal(euro.market, "euro_area");
assert.ok(us.sessions.length > 1_000);
assert.ok(euro.sessions.length > 700);
assert.ok(report.input.batches.every(({ observations }) => observations.length > 0));
const repo = us.sessions.find(({ day }) => day === "2019-09-17");
assert.equal(repo.values[0], 295);
assert.equal(repo.alert, true);
const explanation = run({ action: "explain_liquidity", input: report.input, market: "us", day: repo.day });
assert.equal(explanation.score, repo.score);
assert.equal(explanation.alert_above, us.fits[repo.fit].threshold);
assert.equal(explanation.alert, true);
assert.equal(explanation.signal_count, 6);
assert.equal(explanation.neighbors.length, 8);
assert.ok(explanation.neighbors.every(({ day }) => day >= explanation.training_from && day <= explanation.training_through));
assert.ok(explanation.training_through < explanation.threshold_from && explanation.threshold_through < explanation.day);
const evidence = {
  recipe: report.recipe, input_sha256: report.input_sha256, selection,
  source_batches: batches.map(({ part, retrieved_at, raw_sha256, observations }) =>
    ({ part, retrieved_at, raw_sha256, fields: observations.length })),
  markets: report.markets.map(({ market, source_fields, withheld_fields, excluded, sessions }) => ({
    market, source_fields, withheld_fields, excluded: excluded.length, sessions: sessions.length,
    first_score: sessions[0].day, last_score: sessions.at(-1).day,
    alerts: sessions.filter(({ alert }) => alert).length,
    near_quarter_end_alerts: sessions.filter(({ alert, quarter_end }) => alert && quarter_end).length,
  })),
  episodes: report.episodes,
  repo_2019_09_17: { session: repo, fit: us.fits[repo.fit], explanation },
};
mkdirSync("dist/liquidity-review", { recursive: true });
writeFileSync("dist/liquidity-review/evidence.json", JSON.stringify(evidence, null, 2) + "\n");
console.log(JSON.stringify({ markets: evidence.markets, episodes: evidence.episodes, repo_2019_09_17: explanation }, null, 2));

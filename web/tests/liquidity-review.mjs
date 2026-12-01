import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { collect_liquidity, collect_sterling_copy, dispatch, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const run = (request) => JSON.parse(dispatch(JSON.stringify(request)));
const selection = { from: "2018-04-03", through: "2026-10-31", markets: ["us", "euro_area", "united_kingdom"] };
const stressDay = "2019-09-17";
const requests = run({ action: "liquidity_plan", selection });
const collectionStarted = performance.now();
let alternativeSecured;
const batches = requests.map(({ part, url, accept, max_bytes }) => {
  try {
    if (part.source === "sterling") {
      const copy = readFileSync(new URL("../../dist/site/public-feeds/sterling-funding.json", import.meta.url));
      return JSON.parse(collect_sterling_copy(JSON.stringify(part), copy));
    }
    const response = execFileSync("curl", [
      "--fail", "--silent", "--show-error", "--retry", "1", "--max-time", "18",
      "--max-filesize", String(max_bytes), "--header", "Accept: " + accept, url,
    ], { maxBuffer: max_bytes });
    const batch = JSON.parse(collect_liquidity(JSON.stringify(part), response));
    if (part.source === "us_secured" && part.from <= stressDay && part.through >= stressDay) {
      const alternative = JSON.parse(response);
      const secured = alternative.refRates.find(({ type, effectiveDate }) => type === "SOFR" && effectiveDate === stressDay);
      assert.ok(typeof secured.volumeInBillions === "number" && secured.volumeInBillions > 0);
      secured.volumeInBillions *= 2;
      alternativeSecured = JSON.parse(collect_liquidity(JSON.stringify(part), Buffer.from(JSON.stringify(alternative))));
    }
    return batch;
  } catch (error) {
    throw new Error(part.source + " " + part.from + " to " + part.through + ". " + String(error?.stderr || error?.message || error), { cause: error });
  }
});
const collection_ms = Math.round(performance.now() - collectionStarted);
const fitStarted = performance.now();
const report = run({ action: "fit_liquidity", input: { selection, batches } });
const fit_ms = Math.round(performance.now() - fitStarted);
const replayStarted = performance.now();
assert.deepEqual(run({ action: "replay_liquidity", report }), report);
const replay_ms = Math.round(performance.now() - replayStarted);
const [us, euro, uk] = report.markets;
assert.equal(us.market, "us");
assert.equal(euro.market, "euro_area");
assert.equal(uk.market, "united_kingdom");
assert.deepEqual(report.markets.map(({ features }) => features.length), [6, 5, 5]);
assert.ok(us.sessions.length > 1_000);
assert.ok(euro.sessions.length > 700);
assert.ok(report.input.batches.every(({ observations }) => observations.length > 0));
const repo = us.sessions.find(({ day }) => day === stressDay);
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
assert.ok(alternativeSecured, "Expected the official secured response containing the repo shock");
const alternativeInput = { selection, batches: batches.map((batch) => batch.part.source === alternativeSecured.part.source
  && batch.part.from === alternativeSecured.part.from ? alternativeSecured : batch) };
const counterfactual = run({ action: "explain_liquidity", input: alternativeInput, market: "us", day: stressDay });
assert.equal(counterfactual.alert_above, explanation.alert_above);
assert.notEqual(counterfactual.score, explanation.score, "Changing trading volume alone must change the score");
const alternative = run({ action: "fit_liquidity", input: alternativeInput });
const pattern = us.patterns.scores.find(({ days }) => days.at(-1) === stressDay);
const alteredPattern = alternative.markets[0].patterns.scores.find(({ days }) => days.at(-1) === stressDay);
const forest = us.isolation.scores.find(({ day }) => day === stressDay);
const alteredForest = alternative.markets[0].isolation.scores.find(({ day }) => day === stressDay);
assert.ok(forest && alteredForest);
assert.equal(us.isolation.alert_levels[forest.fit], alternative.markets[0].isolation.alert_levels[alteredForest.fit]);
assert.equal(pattern.alert, true);
assert.notEqual(alteredPattern.score, pattern.score);
assert.deepEqual(alternative.markets[0].patterns.fits[alteredPattern.fit], us.patterns.fits[pattern.fit]);
for (const market of report.markets) {
  const scores = market.patterns.scores;
  assert.ok(scores.length > 1_000, "Expected years of matched sessions in every market");
  assert.equal(market.isolation.trees, 128);
  assert.equal(market.isolation.patterns_per_tree, 128);
  assert.equal(market.isolation.alert_levels.length, market.patterns.fits.length);
  assert.equal(market.isolation.scores.length, scores.length);
  assert.ok(market.isolation.scores.some((row) => row.signal_effects.slice(1).some((effect) => effect !== 0)));
  for (const [index, row] of market.isolation.scores.entries()) {
    assert.equal(row.day, scores[index].days.at(-1));
    assert.equal(row.fit, scores[index].fit);
    assert.ok(row.score >= 0 && row.score <= 1);
    assert.equal(row.alert, row.score > market.isolation.alert_levels[row.fit]);
    assert.equal(row.signal_effects.length, market.features.length);
    assert.ok(row.signal_effects.every((effect) => Number.isFinite(effect) && Math.abs(effect) <= 1));
  }
  for (const { days, fit, score, alert, single_day_score, single_day_alert } of scores) {
    const window = market.patterns.fits[fit];
    assert.ok(window.training_through < window.calibration_from && window.calibration_through < days[0]);
    assert.ok(window.training_patterns >= 200 && window.calibration_patterns >= 45);
    assert.ok(Number.isFinite(score) && Number.isFinite(single_day_score));
    assert.equal(alert, score > window.alert_above);
    assert.equal(single_day_alert, single_day_score > window.single_day_alert_above);
  }
}
function compareWindow(market, { id, from, through }) {
  const contains = (day) => from <= day && day <= through;
  const rows = market.patterns.scores.filter(({ days }) => contains(days.at(-1)));
  const flagged = rows.filter(({ alert }) => alert);
  const single = rows.filter(({ single_day_alert }) => single_day_alert);
  const forest = market.isolation.scores.filter(({ day, alert }) => contains(day) && alert);
  return {
    id, market: market.market, from, through,
    daily_available: market.sessions.filter(({ day }) => contains(day)).length,
    paired_scored: rows.length, pattern_alerts: flagged.length, single_day_alerts: single.length,
    forest_alerts: forest.length,
    first_forest_alert: forest[0]?.day ?? null,
    first_pattern_alert: flagged[0]?.days.at(-1) ?? null,
    first_single_day_alert: single[0]?.days.at(-1) ?? null,
  };
}
const matched = report.markets.flatMap((market) => {
  const windows = [
    { id: "overall", from: selection.from, through: selection.through },
    { id: "later_evaluation", from: "2025-01-01", through: selection.through },
    ...report.episodes.filter(({ id, market: selected }) => id !== "comparison" && selected === market.market),
  ];
  if (market.market === "us") {
    windows.push({ id: "april_2025", from: "2025-04-02", through: "2025-04-16" },
      { id: "late_2025", from: "2025-09-24", through: "2025-12-31" });
  }
  return windows.map((window) => compareWindow(market, window));
});
const evidence = {
  recipe: report.recipe, input_sha256: report.input_sha256, selection,
  timing_ms: { collection: collection_ms, fit: fit_ms, replay: replay_ms },
  received_fields: batches.reduce((total, { observations }) => total + observations.length, 0),
  volume_check: { day: stressDay, score: explanation.score, doubled_volume_score: counterfactual.score },
  source_batches: batches.map(({ part, retrieved_at, raw_sha256, observations, published_copy }) =>
    ({ part, retrieved_at, raw_sha256, fields: observations.length, published_copy })),
  markets: report.markets.map(({ market, features, source_fields, withheld_fields, excluded, sessions, isolation }) => ({
    market, source_fields, withheld_fields, excluded: excluded.length, sessions: sessions.length,
    funding_signals: features.length, forest_fit_windows: isolation.alert_levels.length,
    matched_later_sessions: isolation.scores.length,
    first_score: sessions[0].day, last_score: sessions.at(-1).day,
    alerts: sessions.filter(({ alert }) => alert).length,
    near_quarter_end_alerts: sessions.filter(({ alert, quarter_end }) => alert && quarter_end).length,
  })),
  episodes: report.episodes,
  repo_2019_09_17: { session: repo, fit: us.fits[repo.fit], explanation },
  three_session_comparison: matched,
  repo_pattern: { pattern, fit: us.patterns.fits[pattern.fit], changed_volume_score: alteredPattern.score },
  repo_isolation: { ...forest, threshold: us.isolation.alert_levels[forest.fit], changed_volume_score: alteredForest.score },
  isolation_recipe: us.isolation.recipe,
};
mkdirSync("dist/liquidity-review", { recursive: true });
writeFileSync("dist/liquidity-review/evidence.json", JSON.stringify(evidence, null, 2) + "\n");
console.log(JSON.stringify({
  received_fields: evidence.received_fields, source_batches: batches.length,
  markets: evidence.markets, three_session_comparison: matched, repo_pattern: evidence.repo_pattern,
  repo_isolation: evidence.repo_isolation, timing_ms: evidence.timing_ms, volume_check: evidence.volume_check,
}, null, 2));

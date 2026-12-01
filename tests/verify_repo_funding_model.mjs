import { strict as assert } from "node:assert";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
const market = report.markets.find(({ market }) => market === "us");
const review = market.repo_comparison;
assert.equal(review.features.length, 8);
assert.ok(review.matched_sessions > 1400 && review.scores.length > 1000);
assert.equal(review.review_windows[0].compared, review.scores.length);
assert.deepEqual(review.features.slice(0, 6), market.features);
const sourcePositions = review.sources.map((source, index) => {
  const raw = report.input.repo_balances[index].raw;
  assert.equal(createHash("sha256").update(raw).digest("hex"), source.response_sha256);
  const { timeseries } = JSON.parse(raw)[source.series_key];
  const positions = new Map(timeseries.aggregation);
  for (const [day] of timeseries.disclosure_edits) {
    if (source.window.from <= day && day <= source.window.through) positions.set(day, null);
  }
  assert.equal(positions.size, source.positions);
  assert.equal([...positions.values()].filter((value) => value === null).length, source.unavailable);
  return positions;
});
const sessions = new Map(market.sessions.map((session, index) => [session.day, index]));
for (const [index, score] of review.scores.entries()) {
  const [start, middle, day] = score.days;
  const fit = review.fits[score.fit];
  assert.ok(fit.training_through < fit.calibration_from && fit.calibration_through < start);
  assert.ok(!index || review.scores[index - 1].days[2] < day, "Every matched date must be unique and ordered");
  assert.equal(score.signal_effects.length, 8);
  assert.equal(score.rates_and_trades_alert, score.rates_and_trades_score > fit.rates_and_trades_alert_above);
  assert.equal(score.with_repo_balances_alert, score.with_repo_balances_score > fit.with_repo_balances_alert_above);
  assert.ok(sessions.get(start) + 1 === sessions.get(middle) && sessions.get(middle) + 1 === sessions.get(day));
  const previous = market.sessions[sessions.get(day) - 1].day;
  const previousBeforePattern = market.sessions[sessions.get(start) - 1].day;
  assert.ok(fit.calibration_through < previousBeforePattern, "Alert-setting uses earlier position dates");
  for (const [source, positions] of sourcePositions.entries()) {
    assert.ok([previousBeforePattern, start, middle, day].every((date) => positions.get(date) > 0));
    const change = 100 * Math.log(positions.get(day) / positions.get(previous));
    assert.ok(Math.abs(change - score.repo_balance_changes[source]) <= 0.000051);
  }
}
const march = review.review_windows.find(({ name }) => name === "March 2023 US banking stress");
const recent = review.review_windows.find(({ name }) => name === "January 2025 through October 2026");
assert.equal(march.compared, 5);
assert.ok(review.scores.some((score) => score.rates_and_trades_alert !== score.with_repo_balances_alert));
const marchScores = review.scores.filter(({ days }) => march.from <= days[2] && days[2] <= march.through);
console.log(JSON.stringify({
  input_sha256: report.input_sha256,
  recipe: review.recipe,
  base_source_fields: market.source_fields,
  signals: review.features.length,
  sources: review.sources,
  matched_sessions: review.matched_sessions,
  sessions_missing_balances: review.sessions_missing_balances,
  fits: review.fits.length,
  review_windows: review.review_windows,
  eligible_for_sealed_validation: march.with_repo_balances_flags > march.rates_and_trades_flags
    && recent.with_repo_balances_flags <= recent.rates_and_trades_flags,
  march_scores: marchScores,
}, null, 2));

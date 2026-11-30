import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const [reportFile, summaryFile] = process.argv.slice(2);
const report = JSON.parse(readFileSync(reportFile, "utf8"));
const summary = JSON.parse(readFileSync(summaryFile, "utf8"));
const methodNames = ["repo_rate", "fed_borrowing", "funding_markets", "joint_funding"];
const releaseFor = new Map(report.input.borrowing.releases.map((release) => [release.observed_on, release]));
const weeks = [...report.weeks, ...report.unavailable].map(({ wednesday }) => wednesday).sort();
const dayMillis = 86_400_000;
assert.equal(new Set(weeks).size, weeks.length);
assert.equal(weeks[0], "2018-04-04");
assert.equal(weeks.at(-1), "2026-10-28");
assert.equal(weeks.length, 1 + (Date.parse(weeks.at(-1)) - Date.parse(weeks[0])) / (7 * dayMillis));
assert.equal(summary.scored, report.weeks.length);
assert.ok(report.weeks.length >= 200, "The study needs enough matched weekly samples.");

for (const week of report.weeks) {
  const wednesday = Date.parse(week.wednesday);
  const prior = new Date(wednesday - 7 * dayMillis).toISOString().slice(0, 10);
  const currentRelease = releaseFor.get(week.wednesday);
  const priorRelease = releaseFor.get(prior);
  assert.ok(week.market_days.length >= 3);
  assert.ok(week.market_days.every((day) => Date.parse(day) <= wednesday && wednesday - Date.parse(day) <= 6 * dayMillis));
  assert.ok(week.training_from <= week.training_through && week.training_through < week.calibration_from);
  assert.ok(week.calibration_from <= week.calibration_through && week.calibration_through < week.wednesday);
  assert.ok(week.borrowing.public_by <= week.checked_at && week.borrowing.prior_public_by <= week.checked_at);
  assert.equal(week.borrowing.week_change_usd_millions, currentRelease.usd_millions - priorRelease.usd_millions);
  const change = Math.log1p(currentRelease.usd_millions / 1000) - Math.log1p(priorRelease.usd_millions / 1000);
  assert.ok(Math.abs(week.values[6] - change) < 0.000051);
  assert.deepEqual(week.scores.map(({ method }) => method), methodNames);
  assert.ok(week.scores.every(({ score, alert_above, alert }) => alert === (score > alert_above)));
}
for (const period of report.periods) {
  const matches = report.weeks.filter(({ wednesday }) => period.from <= wednesday && wednesday <= period.through);
  assert.equal(period.scored, matches.length);
  for (const [index, method] of period.methods.entries()) {
    const alerts = matches.filter((week) => week.scores[index].alert);
    assert.equal(method.weeks_alerted, alerts.length);
    assert.equal(method.first_alert, alerts[0]?.checked_at ?? null);
  }
}
const bankStress = report.weeks.find(({ wednesday }) => wednesday === "2023-03-15");
assert.equal(bankStress.borrowing.public_by, "2023-03-16T20:30:00Z");
assert.equal(bankStress.borrowing.week_change_usd_millions, 148_272);
assert.equal(bankStress.checked_at, "2023-03-18T04:00:00Z");
const reasons = {};
for (const { reason } of report.unavailable) reasons[reason] = (reasons[reason] ?? 0) + 1;
console.log(JSON.stringify({
  recipe: report.recipe,
  scored: report.weeks.length,
  unscored: reasons,
  periods: report.periods,
  episodes: report.episodes,
  march_2023: { week: bankStress.wednesday, checked_at: bankStress.checked_at, scores: bankStress.scores },
}, null, 2));

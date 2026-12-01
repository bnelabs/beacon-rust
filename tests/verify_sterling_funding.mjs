import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";

const [rawFile, reportFile, earlierFile] = process.argv.slice(2);
const raw = readFileSync(rawFile);
const [header, ...rawRows] = raw.toString("utf8").trim().split(/\r?\n/);
assert.equal(header, "DATE,IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR");
const keys = ["sonia", "sonia_p10", "sonia_p25", "sonia_p75", "sonia_p90", "sonia_volume", "boe_bank_rate"];
const monthIndex = Object.fromEntries("Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ")
  .map((name, i) => [name, String(i + 1).padStart(2, "0")]));
const rows = rawRows.map((row) => {
  const [textDate, ...fields] = row.split(",");
  const [day, month, year] = textDate.split(" ");
  const date = year + "-" + monthIndex[month] + "-" + day.padStart(2, "0");
  assert.equal(fields.length, keys.length);
  const values = fields.map((field) => ["", "..", "N/A"].includes(field) ? null : Number(field));
  assert.ok(values.every((value) => value === null || Number.isFinite(value)));
  return { date, values };
});
const report = JSON.parse(readFileSync(reportFile, "utf8"));
const earlier = JSON.parse(readFileSync(earlierFile, "utf8"));
const [batch] = report.input.batches;
assert.equal(batch.raw_sha256, createHash("sha256").update(raw).digest("hex"));
assert.equal(batch.part.source, "sterling");
assert.equal(batch.part.from, "2018-04-23");
assert.equal(batch.part.through, "2026-10-31");
assert.ok(rows.length > 2100);
assert.deepEqual(batch.observations, rows.flatMap(({ date, values }) =>
  values.map((value, i) => ({ day: date, signal: keys[i], value }))));

const usable = rows.filter(({ values: [base, p10, p25, p75, p90, volume, policy] }) =>
  [base, p10, p25, p75, p90, volume, policy].every((value) => value !== null) &&
  volume > 0 && p10 <= p25 && p25 <= p75 && p75 <= p90);
const [market] = report.markets;
assert.equal(market.market, "united_kingdom");
const contingency = market.excluded.find((row) => row.day === "2023-02-10");
assert.equal(contingency.reason, "contingency");
assert.deepEqual(contingency.missing, keys.slice(1, 6));
assert.ok(!market.sessions.some((row) => row.day === "2023-02-10"));
const dates = new Map(usable.slice(20).map((row, i) => [row.date, i + 20]));
for (const session of market.sessions) {
  const index = dates.get(session.day);
  assert.ok(index !== undefined);
  const [base, p10, p25, p75, p90, volume, policy] = usable[index].values;
  const earlierVolumes = usable.slice(index - 20, index).map(({ values }) => values[5]).sort((a, b) => a - b);
  const previousMedian = (earlierVolumes[9] + earlierVolumes[10]) / 2;
  const expected = [
    100 * (base - policy), 100 * (p75 - p25), 100 * (p90 - p75), 100 * (p25 - p10),
    100 * (volume / previousMedian - 1),
  ];
  assert.equal(session.values.length, expected.length);
  session.values.forEach((value, i) => assert.ok(Math.abs(value - expected[i]) < 0.000050001));
}
assert.ok(market.patterns.scores.length > 1600);
assert.equal(market.patterns.scores.length, market.isolation.scores.length);
for (let i = 0; i < market.patterns.scores.length; i++) {
  const pattern = market.patterns.scores[i];
  assert.equal(pattern.days.at(-1), market.isolation.scores[i].day);
  const fit = market.patterns.fits[pattern.fit];
  assert.ok(fit.training_through < fit.calibration_from && fit.calibration_through < pattern.days[0]);
}
const end = earlier.input.selection.through;
const prior = earlier.markets[0];
assert.deepEqual(prior.sessions, market.sessions.filter(({ day }) => day <= end));
assert.deepEqual(prior.patterns.scores, market.patterns.scores.filter(({ days }) => days.at(-1) <= end));
assert.deepEqual(prior.isolation.scores, market.isolation.scores.filter(({ day }) => day <= end));

const windows = [
  ["All dates", "2018-04-23", "2026-10-31"],
  ["Sterling dash for cash", "2020-03-16", "2020-03-24"],
  ["Gilt market disruption", "2022-09-23", "2022-09-30"],
  ["Banking stress", "2023-03-13", "2023-03-17"],
  ["July-August 2023", "2023-07-03", "2023-08-31"],
  ["Later comparison", "2025-01-01", "2026-10-31"],
];
const method = (rows, alert, day) => {
  const flagged = rows.filter(alert);
  return { scored: rows.length, flags: flagged.length, first: flagged.length ? day(flagged[0]) : null };
};
const summary = windows.map(([window, from, to]) => {
  const inside = (day) => day >= from && day <= to;
  const daily = market.sessions.filter(({ day }) => inside(day));
  const patterns = market.patterns.scores.filter(({ days }) => inside(days.at(-1)));
  const forest = market.isolation.scores.filter(({ day }) => inside(day));
  return { window, forest: method(forest, (row) => row.alert, (row) => row.day),
    three_session: method(patterns, (row) => row.alert, (row) => row.days.at(-1)),
    matched_single_session: method(patterns, (row) => row.single_day_alert, (row) => row.days.at(-1)),
    daily: method(daily, (row) => row.alert, (row) => row.day),
    spread_only: method(daily, (row) => row.spread_only_alert, (row) => row.day) };
});
console.log(JSON.stringify({ rows: rows.length, fields: batch.observations.length, raw_sha256: batch.raw_sha256,
  unavailable_fields: market.withheld_fields, excluded_dates: market.excluded.length,
  earlier_daily_matches: prior.sessions.length, earlier_pattern_matches: prior.patterns.scores.length,
  input_sha256: report.input_sha256, summary }, null, 2));

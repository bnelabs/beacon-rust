import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";

const [beacon, input] = process.argv.slice(2);
const funding = JSON.parse(readFileSync(input, "utf8"));
const market = funding.markets.find((entry) => entry.market === "us");
const run = (day, widening, drop, allThree = false) => JSON.parse(execFileSync(beacon, [
  "liquidity", "shock", input, "--market", "us", "--day", day, "--widening-bps", widening,
  "--volume-drop-percent", drop, ...(allThree ? ["--all-three"] : []),
], { encoding: "utf8", timeout: 10_000 }));

const checks = [];
for (const day of ["2019-09-13", "2019-09-17"]) {
  const anchor = market.isolation.scores.find((entry) => entry.day === day);
  assert.ok(anchor, "The official record must cover " + day);
  const prior = market.patterns.fits[anchor.fit];
  const unchanged = run(day, 0, 0);
  assert.deepEqual(unchanged.rates_only, unchanged.observed);
  assert.deepEqual(unchanged.volume_only, unchanged.observed);
  assert.deepEqual(unchanged.combined, unchanged.observed);
  for (const allThree of [false, true]) {
    const result = run(day, 25, 30, allThree);
    assert.deepEqual(result.observed, { score: anchor.score, alert: anchor.alert });
    assert.equal(result.alert_above, market.isolation.alert_levels[anchor.fit]);
    assert.equal(result.calibration_through, prior.calibration_through);
    assert.equal(result.training_through, prior.training_through);
    assert.equal(result.input_sha256, funding.input_sha256);
    assert.equal(result.changes.length, allThree ? 3 : 1);
    assert.equal(result.days.at(-1), day);
    assert.ok(result.calibration_through < result.days[0]);
    for (const change of result.changes) {
      const session = market.sessions.find((entry) => entry.day === change.day);
      assert.ok(session);
      assert.equal(change.premium_before_bps, session.values[0]);
      assert.equal(change.volume_before_vs_median_percent, session.values[4]);
      assert.ok(Math.abs(change.premium_after_bps - session.values[0] - 25) < 1e-9);
      assert.ok(Math.abs(change.volume_after_vs_median_percent - ((100 + session.values[4]) * 0.7 - 100)) < 0.000051);
    }
    for (const reading of [result.observed, result.rates_only, result.volume_only, result.combined]) {
      assert.equal(reading.alert, reading.score > result.alert_above);
    }
    checks.push(result);
  }
}
assert.ok(checks.some((result) => result.observed.score !== result.combined.score));
console.log(JSON.stringify(checks, null, 2));

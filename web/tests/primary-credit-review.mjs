import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dispatch, import_fed_borrowing, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const rows = [
  ["2019-09-19", "2019-09-18", 4],
  ["2020-03-19", "2020-03-18", 28_224],
  ["2020-03-26", "2020-03-25", 50_768],
  ["2023-03-09", "2023-03-08", 4_581],
  ["2023-03-16", "2023-03-15", 152_853],
  ["2023-03-23", "2023-03-22", 110_248],
  ["2026-11-27", "2026-11-25", 8_886],
];
let archive = null;
for (const [released, observed, amount] of rows) {
  const url = "https://www.federalreserve.gov/releases/h41/" + released.replaceAll("-", "") + "/";
  const body = execFileSync("curl", [
    "--fail", "--silent", "--show-error", "--compressed", "--max-time", "16", "--max-filesize", "2097152", url,
  ], { maxBuffer: 2 * 1024 * 1024 });
  archive = JSON.parse(import_fed_borrowing(JSON.stringify(archive), false, body));
  const record = archive.releases.at(-1);
  assert.equal(record.released_on, released);
  assert.equal(record.observed_on, observed);
  assert.equal(record.usd_millions, amount);
  console.log(released, observed, amount, record.published_at, record.source_sha256);
}
const view = (cutoff, clock = "public") =>
  JSON.parse(dispatch(JSON.stringify({ action: "inspect_fed_borrowing", archive, cutoff, clock })));
assert.equal(view("2023-03-16T20:29:59Z").releases[0].usd_millions, 4_581);
assert.equal(view("2023-03-16T20:30:00Z").releases[0].usd_millions, 152_853);
assert.equal(view("2023-03-16T20:30:00Z").weekly_change_usd_millions, 148_272);
assert.equal(view("2023-03-16T20:30:00Z", "local").releases.length, 0);

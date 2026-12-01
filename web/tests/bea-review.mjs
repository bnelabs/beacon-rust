import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { dispatch, initSync, parse_bea_workbook } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const [workbookFile, copyFile] = process.argv.slice(2);
const original = readFileSync(workbookFile);
const workbook = JSON.parse(readFileSync(copyFile, "utf8"));
const local = JSON.parse(parse_bea_workbook(original));
assert.equal(workbook.source_sha256, createHash("sha256").update(original).digest("hex"));
assert.deepEqual(workbook.releases, local.releases);
assert.ok(workbook.releases.length >= 1079);
const run = (request) => JSON.parse(dispatch(JSON.stringify(request)));
const { archive, added } = run({ action: "accept_bea", workbook, archive: null });
assert.equal(added, workbook.releases.length);
assert.deepEqual(run({ action: "accept_bea", archive, workbook: local }), { archive, added: 0 });
const query = (cutoff, clock = "public", quarter = "2024Q1", csv = false) =>
  run({ action: "inspect_bea", archive, cutoff, clock, quarter, csv });
const advance = query("2024-05-30T12:29:59Z");
const revised = query("2024-05-30T12:30:00Z");
assert.equal(advance.releases.length, 1);
assert.equal(advance.releases[0].release.real_gdp_growth_annualized_pct, 1.6);
assert.equal(advance.releases[0].release.gdi_usd_billions, null);
assert.equal(advance.releases[0].public_by, "2024-04-25T12:30:00Z");
assert.equal(revised.releases.length, 2);
assert.equal(revised.releases[0].release.real_gdp_growth_annualized_pct, 1.3);
assert.equal(revised.releases[0].release.real_gdi_growth_annualized_pct, 1.5);
assert.equal(revised.releases[0].public_by, "2024-05-30T12:30:00Z");
assert.equal(query("2024-06-28T03:59:59Z").releases.length, 2);
assert.equal(query("2024-06-28T04:00:00Z").releases[0].release.stage, "third");
assert.equal(query("2024-05-30T12:30:00Z", "local").releases.length, 0);
assert.ok(Date.parse(advance.releases[0].first_seen_at) >= Date.parse(workbook.read_at));
const quarters = query(null, "public", null);
assert.ok(quarters.releases.length >= 99);
assert.equal(quarters.releases.length, new Set(quarters.releases.map((row) => row.release.quarter)).size);
assert.equal(query(revised.cutoff, "public", "2024Q1", true).input_sha256, revised.input_sha256);
const backup = run({ action: "backup", state: { datasets: [], monitoring: [], bea: archive } });
assert.deepEqual(run({ action: "verify_backup", archive: backup }).state.bea, archive);
console.log(JSON.stringify({
  estimates: added, quarters: quarters.releases.length,
  available_from: quarters.releases.at(-1).release.quarter,
  latest: quarters.releases[0].release,
  source_sha256: workbook.source_sha256,
  known_advance: advance.releases[0].release.real_gdp_growth_annualized_pct,
  known_revision: revised.releases[0].release.real_gdp_growth_annualized_pct,
  known_revision_at: revised.releases[0].public_by,
}));

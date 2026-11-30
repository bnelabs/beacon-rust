import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { import_filings, initSync } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const body = readFileSync(process.argv[2]);
const request = { company: "19617", history: null, older_file: null };
const { imported, view, history } = JSON.parse(import_filings(JSON.stringify(request), body));
assert.ok(imported.source_rows > 3);
assert.equal(imported.company, 19617);
assert.ok(view.filings.some(({ filing }) => filing.form === "10-Q"));
assert.ok(view.filings.some(({ filing }) => filing.accepted_at));
const repeated = JSON.parse(import_filings(JSON.stringify({ ...request, history }), body));
assert.equal(repeated.imported.added_or_revised, 0);
assert.deepEqual(repeated.imported.receipt, imported.receipt);
console.log(JSON.stringify({
  company: imported.company,
  received_rows: imported.source_rows,
  corporate_filings: view.filings.length,
  earlier_files: view.older_files.length,
  latest_period: view.filings.find(({ filing }) => filing.form === "10-Q").filing.period_end,
}));

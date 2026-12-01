import { readFileSync, writeFileSync } from "node:fs";
import { dispatch, initSync, parse_bea_workbook } from "../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const [kind, source, destination] = process.argv.slice(2);
const bytes = readFileSync(source);
const serialized = kind === "xlsx" ? parse_bea_workbook(bytes) : bytes.toString("utf8");
const workbook = JSON.parse(serialized);
const result = JSON.parse(dispatch(JSON.stringify({ action: "accept_bea", archive: null, workbook })));
if (result.added !== workbook.releases.length) throw new Error("The prepared BEA copy is incomplete.");
// Publish only the fields emitted by the Rust parser, with a replayable checksum.
writeFileSync(destination, JSON.stringify(workbook) + "\n");
console.log(JSON.stringify({
  last_update: workbook.updated_on, read_at: workbook.read_at, estimates: result.added,
  source_sha256: workbook.source_sha256, content_sha256: workbook.content_sha256,
}));

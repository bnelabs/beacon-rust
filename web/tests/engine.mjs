import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import test from "node:test";
import { collect_sterling_copy, dispatch, finish_monitor, finish_releases, import_archive, import_csv, import_fed_borrowing, import_filings, initSync, render_report } from "../../dist/site/pkg/beacon_wasm.js";

initSync({ module: readFileSync(new URL("../../dist/site/pkg/beacon_wasm_bg.wasm", import.meta.url)) });
const run = (request) => JSON.parse(dispatch(JSON.stringify(request)));
const file = (name) => readFileSync(new URL("../../examples/bis-march-2023/" + name, import.meta.url), "utf8");

test("the portable Fed archive uses the official publication instant and the separate receipt clock", () => {
  const source = readFileSync(new URL("../../fixtures/primary-credit/fed-march-2023.json", import.meta.url));
  const archive = JSON.parse(import_fed_borrowing("null", true, source));
  assert.deepEqual(JSON.parse(import_fed_borrowing(JSON.stringify(archive), true, source)), archive);
  const options = { action: "inspect_fed_borrowing", archive, cutoff: "2023-03-16T20:30:00Z", clock: "public" };
  assert.equal(run({ ...options, cutoff: "2023-03-16T20:29:59Z" }).releases[0].usd_millions, 4581);
  const visible = run(options);
  assert.equal(visible.releases[0].usd_millions, 152853);
  assert.equal(visible.weekly_change_usd_millions, 148272);
  assert.equal(run({ ...options, clock: "local" }).releases.length, 0);
  archive.releases[0].usd_millions++;
  assert.throws(() => run(options), /checksum/);
});

test("saved SEC company and receipt keys can reopen in a browser workspace and its backup", () => {
  const bytes = readFileSync(new URL("../../fixtures/filings/jpm-filings-excerpt.json", import.meta.url));
  const { imported, history } = JSON.parse(import_filings(JSON.stringify({
    company: "19617", history: null, older_file: null,
  }), bytes));
  const request = {
    action: "filings", history, company: "19617", cutoff: imported.receipt.first_seen_at,
  };
  const view = run(request);
  assert.equal(view.filings.length, 3);
  assert.equal(view.filings[0].filing.period_end, "2026-09-30");
  assert.equal(run({ ...request, cutoff: "2026-11-10" }).filings.length, 0);
  const archive = run({ action: "backup", state: { datasets: [], monitoring: [], filings: history } });
  const copy = run({ action: "verify_backup", archive });
  assert.deepEqual(run({ ...request, history: copy.state.filings }), view);
});

test("the real BIS case reuses the certified input and replays exactly", () => {
  const baseline = run({ action: "study", funding_freeze: false });
  const stress = run({ action: "study", funding_freeze: true });
  assert.equal(baseline.inputs.network.data.liabilities.length, 90);
  assert.equal(baseline.result.total_nominal, 1_538_519_738_000);
  assert.equal(baseline.result.total_shortfall, 0);
  assert.deepEqual(baseline.certificate, stress.certificate);
  assert.equal(stress.result.institutions.filter((item) => item.defaulted).length, 8);
  assert.ok(Math.abs(stress.result.total_shortfall - 154_716_190_469.91418) < 0.01);
  assert.ok(stress.result.residual_max_abs < 0.001);
  assert.deepEqual(run({ action: "replay", result: stress }), stress);
  const csv = run({ action: "csv", result: stress }).csv;
  assert.ok(csv.includes(stress.certificate.input_digest));
  assert.equal(csv.trim().split("\n").length, 11);
  const pdf = render_report("pdf", JSON.stringify(stress));
  const workbook = render_report("xlsx", JSON.stringify(stress));
  assert.equal(Buffer.from(pdf.subarray(0, 4)).toString(), "%PDF");
  assert.equal(Buffer.from(workbook.subarray(0, 2)).toString(), "PK");
});

test("an import keeps exact local receipt semantics and makes portable backups", () => {
  const request = { action: "import", manifest: file("manifest.json"), observations: file("observations.csv"), exposures: file("exposures.csv") };
  const first = run(request);
  const encoded = [request.manifest, request.observations, request.exposures].map((text) => new TextEncoder().encode(text));
  const withBom = Buffer.concat([Buffer.from([0xef, 0xbb, 0xbf]), encoded[1]]);
  const exact = JSON.parse(import_csv(encoded[0], withBom, encoded[2], "null"));
  assert.equal(exact.dataset.observations[0].receipt.raw_files.observations_sha256, createHash("sha256").update(withBom).digest("hex"));
  assert.equal(first.summary.inserted_network_editions, 1);
  assert.equal(run({ ...request, previous: first.dataset }).summary.already_present, 2);
  assert.equal(run({ action: "inspect", dataset: first.dataset, cutoff: "2023-03-31" }).inputs.network, null);
  const archive = run({ action: "backup", state: { datasets: [first.dataset], monitoring: [] } });
  assert.deepEqual(run({ action: "verify_backup", archive }), archive);
  archive.content_sha256 = "0".repeat(64);
  assert.throws(() => run({ action: "verify_backup", archive }), /digest/);
});

test("the calculation reports and tools use the shared Rust routines", () => {
  for (const kind of ["priority", "forced_sales", "funding", "regulatory", "estimated_links", "price_fit", "portfolio_overlap"]) {
    const { input, settings } = run({ action: "scenario_template", kind });
    const report = run({ action: "scenario", kind });
    assert.deepEqual(run({ action: "scenario", kind, input, settings }), report);
    assert.deepEqual(run({ action: "replay_scenario", kind, report }), report);
    const summary = run({ action: "scenario_summary", kind, input, settings });
    assert.equal(summary.input_checksum, report.input_digest ?? report.input_sha256);
    assert.match(summary.report_sha256, /^[0-9a-f]{64}$/);
    assert.deepEqual(run({ action: "scenario_replay_summary", kind, report }), { ...summary, replayed: true });
    const saved = run({ action: "scenario_inputs", kind, report });
    assert.deepEqual(run({ action: "scenario_case", case: saved }), report);
    if (kind === "priority") {
      settings.max_iterations = 1;
      input.title = "Custom payment priority";
      const changed = run({ action: "scenario", kind, input, settings });
      assert.equal(changed.inputs.title, input.title);
      assert.equal(changed.settings.max_iterations, 1);
      assert.notEqual(changed.scenario_digest, report.scenario_digest);
      const changedSummary = run({ action: "scenario_summary", kind, input, settings });
      assert.notEqual(changedSummary.report_sha256, summary.report_sha256);
      changed.result.total_paid++;
      assert.throws(() => run({ action: "scenario_replay_summary", kind, report: changed }), /replay differs/i);
    }
    if (kind === "price_fit") assert.equal(run({ action: "check_price_fit", report }).usable, true);
  }
  assert.equal(run({ action: "models", id: "price-impact" }).id, "price-impact");
});

test("monitoring certifies exact provider bytes and stores a scheduled alert", () => {
  const call = (operation, args = {}) => run({ action: "monitor", operation, ...args });
  const id = "nyfed-sofr";
  const direct = call("list").filter((feed) => feed.direct);
  assert.equal(direct.length, 19);
  assert.ok(direct.some(({ contract }) => contract.id === "nyfed-overnight-rrp"));
  for (const [id, item] of [["ecb-bank-lcr", "I3017"], ["ecb-bank-cet1", "I4008"], ["ecb-bank-npl", "I7005"]]) {
    const configured = direct.find(({ contract }) => contract.id === id);
    assert.equal(configured.contract.unit, "percent");
    assert.equal(configured.contract.cadence, "quarterly");
    const { request } = call("prepare", { id, scheduled: false });
    assert.equal(request.url, "https://data-api.ecb.europa.eu/service/data/SUP/" + configured.contract.series_key.slice(4));
    assert.ok(request.url.includes("." + item + "."));
    assert.match(request.parameters.startPeriod, /^\d{4}-Q[1-4]$/);
  }
  for (const [id, mnemonic] of [
    ["ofr-repo-overnight-open", "REPO-DVP_OV_OO-P"],
    ["ofr-repo-over-30d", "REPO-DVP_OV_G30-P"],
    ["ofr-repo-overnight-open-final", "REPO-DVP_OV_OO-F"],
    ["ofr-repo-over-30d-final", "REPO-DVP_OV_G30-F"],
  ]) {
    const entry = direct.find(({ contract }) => contract.id === id);
    assert.equal(entry.contract.unit, "usd_billions");
    assert.equal(entry.contract.series_key, mnemonic);
    const { request } = call("prepare", { id, scheduled: false });
    assert.equal(request.parameters.mnemonic, mnemonic);
    assert.equal(request.url, "https://data.financialresearch.gov/v1/series/full");
  }
  const treasury = call("prepare", { id: "cftc-treasury-net-short", scheduled: false });
  assert.ok(treasury.request.url.endsWith("/resource/gpe5-46if.json"));
  assert.match(treasury.request.parameters.$where, /cftc_contract_market_code='043602'/);
  const household = call("prepare", { id: "imf-us-household-debt", scheduled: false });
  assert.equal(household.request.url, "./public-feeds/imf-us-household-debt.json");
  assert.equal(household.request.snapshot, true);
  const fdic = call("prepare", { id: "fdic-chase-deposits", scheduled: false });
  assert.equal(fdic.request.url, "https://api.fdic.gov/banks/financials");
  assert.equal(fdic.request.parameters.fields, "CERT,REPDTE,DEPDOM");
  assert.match(fdic.request.parameters.filters, /^CERT:628 AND REPDTE:\[\d{8} TO \d{8}\]$/);
  const credit = call("prepare", { id: "world-bank-us-bank-credit", scheduled: false });
  assert.ok(credit.request.url.endsWith("/USA/indicator/FD.AST.PRVT.GD.ZS"));
  assert.equal(credit.request.parameters.source, "2");
  const cpi = call("prepare", { id: "bls-cpi", scheduled: false });
  assert.ok(cpi.request.url.endsWith("CUUR0000SA0"));
  assert.equal(Number(cpi.window.through.slice(0, 4)) - Number(cpi.window.from.slice(0, 4)), 2);
  const { history } = call("configure", {
    id, interval: 2, threshold: { direction: "at_or_above", amount: 3 },
  });
  const { started, window, ticket, history: claimed } = call("prepare", { id, history, scheduled: true });
  const source = new Uint8Array(Buffer.from(JSON.stringify({
    refRates: [{ effectiveDate: window.through, type: "SOFR", percentRate: 3.13 }],
  })));
  const { history: saved, view } = JSON.parse(finish_monitor(JSON.stringify({ started, window, ticket, history: claimed }), source));
  assert.equal(view.observations[0].observation.value, 3.13);
  assert.equal(view.alerts.length, 1);
  const [check] = view.provider_checks;
  assert.equal(check.refresh.health, "available");
  assert.deepEqual(check.request_window, window);
  assert.equal(check.receipt.received_at, view.observations[0].first_seen_at);
  assert.equal(check.receipt.response_sha256, createHash("sha256").update(source).digest("hex"));
  assert.equal(check.receipt.represented_periods, 1);
  const backup = run({ action: "backup", state: { datasets: [], monitoring: [saved] } });
  const restored = run({ action: "verify_backup", archive: backup }).state.monitoring[0];
  const earlier = call("inspect", { id, history: restored, cutoff: check.refresh.finished_at });
  assert.deepEqual(earlier.provider_checks, [check]);
  assert.equal(call("prepare", { id, history: saved, scheduled: true }), null);
  assert.deepEqual(call("inspect", { id, history: saved }).alerts, view.alerts);
  assert.throws(() => call("prepare", { id: "fred-rrp", scheduled: false }), /available as saved history/);
});

test("saved jobs keep exact inputs and fence results from canceled attempts", () => {
  const { dataset } = run({ action: "import", manifest: file("manifest.json"), observations: file("observations.csv"), exposures: file("exposures.csv") });
  const cutoff = new Date().toISOString().slice(0, 10);
  const call = (operation, args) => run({ action: "queue", operation, ...args });
  const { job } = call("add", { entries: [], dataset, cutoff });
  assert.equal(call("add", { entries: [job.entry], dataset, cutoff }).existing, job.entry.id);
  const running = call("start", { job });
  const ended = call("cancel", { job: running });
  const result = call("calculate", { request: running.request });
  const late = call("finish", { job: ended, started: running.entry.state.started_at, result });
  assert.equal(late, null);
  const retry = call("retry", { entries: [ended.entry], original: ended }).job;
  assert.equal(retry.entry.retry_of, ended.entry.id);
  const current = call("start", { job: retry });
  const completed = call("finish", { job: current, started: current.entry.state.started_at, result });
  assert.equal(completed.entry.state.status, "completed");
  const archive = run({ action: "backup", state: { datasets: [dataset], monitoring: [], clearing_jobs: [ended, completed] } });
  assert.equal(run({ action: "verify_backup", archive }).state.clearing_jobs.length, 2);
});

test("a saved EBA scenario uses the same queue and opens the original calculation", () => {
  const method = "portfolio_overlap";
  const report = run({ action: "scenario", kind: method });
  const saved = JSON.stringify(run({ action: "scenario_inputs", kind: method, report }));
  const queue = (operation, args) => run({ action: "queue", operation, ...args });
  const { job } = queue("add_scenario", { entries: [], case: saved });
  assert.equal(job.entry.scenario_method, method);
  assert.equal(job.entry.cutoff, undefined);
  assert.equal(queue("add_scenario", { entries: [job.entry], case: saved }).existing, job.entry.id);
  const started = queue("start", { job });
  const canceled = queue("cancel", { job: started });
  const result = queue("calculate", { request: job.request });
  assert.deepEqual(JSON.parse(result.report), report);
  assert.equal(queue("finish", { job: canceled, started: started.entry.state.started_at, result }), null);
  const copy = queue("retry", { entries: [canceled.entry], original: canceled }).job;
  const retried = queue("start", { job: copy });
  assert.throws(() => queue("finish", { job: retried, started: retried.entry.state.started_at,
    result: { ...result, case_sha256: "0".repeat(64) } }), /does not match the saved job inputs/);
  const completed = queue("finish", { job: retried, started: retried.entry.state.started_at, result });
  const archive = run({ action: "backup", state: { datasets: [], monitoring: [], clearing_jobs: [canceled, completed] } });
  const restored = run({ action: "verify_backup", archive }).state.clearing_jobs.at(-1);
  const opened = queue("result", { job: restored });
  assert.equal(opened.method, method);
  assert.deepEqual(JSON.parse(opened.report_json), report);
  assert.deepEqual(JSON.parse(opened.case_json), JSON.parse(saved));

  const estimate = run({ action: "scenario_template", kind: "estimated_links" });
  const caseText = JSON.stringify({ schema_version: 1, method: "estimated_links", ...estimate })
    .replace(/"seed":\d+/, '"seed":18446744073709551615');
  const next = queue("add_scenario", { entries: [], case: caseText }).job;
  assert.match(next.request.scenario, /"seed":18446744073709551615/);
  const calculation = queue("calculate", { request: next.request });
  assert.match(calculation.report, /"seed":18446744073709551615/);
});

test("the browser imports portable snapshots, exposures and job attachments", () => {
  const read = (kind, name) => readFileSync(new URL("../../fixtures/legacy-" + kind + "/" + name, import.meta.url));
  const expected = [["snapshot", "panel.csv", "legacy"], ["exposure", "matrix.csv", "legacy_exposures"], ["job", "summary.json", "legacy_jobs"]];
  const state = { datasets: [], monitoring: [] };
  for (const [kind, name, slot] of expected) {
    const manifest = read(kind, "export.json").toString();
    const { entry, slot: actual } = JSON.parse(import_archive(kind, manifest, [[name, new Uint8Array(read(kind, name))]]));
    assert.equal(actual, slot);
    const portable = JSON.parse(manifest);
    const original = { snapshot: portable.snapshot, exposure: portable.manifest, job: portable.job }[kind];
    const options = { original: true, unit: portable.unit, instance: portable.instance };
    if (kind === "snapshot") {
      options.mappings = JSON.stringify({ [portable.files[0].code]: portable.files[0].csv.mapping });
      original.files[portable.files[0].code] = "/old-workspace/" + name;
    }
    const opened = JSON.parse(import_archive(kind, JSON.stringify(original), [[name, new Uint8Array(read(kind, name))]], JSON.stringify(options)));
    assert.equal(opened.entry.import_sha256, entry.import_sha256);
    assert.equal(opened.slot, slot);
    state[slot] = [entry];
    assert.throws(() => import_archive(kind, manifest, []), /Choose the related file/);
  }
  const saved = run({ action: "backup", state });
  assert.deepEqual(run({ action: "verify_backup", archive: saved }).state, saved.state);
});

test("the WASM engine certifies official source copies and retains their local receipts", () => {
  const asTimestamp = new Date();
  const today = asTimestamp.toISOString().slice(0, 10);
  const [year, month, day] = today.split("-");
  const months = "Jan Feb Mar Apr May Jun Jul Aug Sep Oct Nov Dec".split(" ");
  const source = "DATE,IUDBEDR\n" + day + " " + months[Number(month) - 1] + " " + year + ",4.25\n";
  const envelope = (id, payload, window) => ({
    schema_version: 1, id, payload, window, retrieved_at: asTimestamp.toISOString(),
    sha256: createHash("sha256").update(payload).digest("hex"),
  });
  const bytes = (value) => new Uint8Array(Buffer.from(typeof value === "string" ? value : JSON.stringify(value)));
  const prepare = (id) => run({ action: "monitor", operation: "prepare", id, scheduled: false });
  const { request: bankRequest, ...bank } = prepare("boe-bank-rate");
  assert.equal(bankRequest.snapshot, true);
  const rate = envelope("boe-bank-rate", source, { from: today, through: today });
  const checked = JSON.parse(finish_monitor(JSON.stringify(bank), bytes(rate)));
  assert.equal(checked.view.observations[0].observation.value, 4.25);
  assert.equal(Date.parse(checked.view.observations[0].response.hosted_retrieved_at), +asTimestamp);
  const tampered = JSON.parse(finish_monitor(JSON.stringify(bank), bytes({ ...rate, sha256: "0".repeat(64) })));
  assert.equal(tampered.view.latest_refresh.health, "rejected");
  assert.throws(() => prepare("fred-rrp"), /saved history/);
  const fixture = (name) => new Uint8Array(readFileSync("fixtures/monitoring/" + name));
  const treasury = prepare("cftc-treasury-net-short");
  const window = { from: "2026-11-03", through: "2026-11-17" };
  const positioned = JSON.parse(finish_monitor(JSON.stringify({
    history: treasury.history, started: treasury.started, window,
  }), fixture("cftc-treasury.json")));
  assert.equal(positioned.view.observations.at(-1).observation.value, 2_482_443);
  assert.equal(positioned.view.observations.at(-1).observation.unit, "contracts");
  assert.equal(positioned.view.observations.at(-1).observation.published_at, null);
  const household = prepare("imf-us-household-debt");
  const debt = envelope("imf-us-household-debt", Buffer.from(fixture("imf-household-debt.json")).toString("utf8"),
    { from: "2020-01-01", through: "2025-09-17" });
  debt.retrieved_at = "2025-09-17T12:00:00.000Z";
  const certifiedDebt = JSON.parse(finish_monitor(JSON.stringify({
    history: household.history, started: household.started, window: household.window,
  }), bytes(debt)));
  assert.equal(certifiedDebt.view.observations.at(-1).observation.value, 71.399727);
  assert.match(certifiedDebt.view.observations.at(-1).response.hosted_retrieved_at, /^2025-09-17/);
  assert.equal(certifiedDebt.view.observations.at(-1).observation.period, "2024-12-31");
  const fred = {
    feed: "fred_rrp", observations: [{
      observation: { provider: "FRED", series_key: "RRPONTSYD", period: "2025-01-08", revision: 1,
        published_at: null, unit: "usd_billions", value: 1.8 },
      first_seen_at: "2025-01-09T00:00:01Z", certified_at: "2025-01-09T00:00:02Z",
      response: { response_sha256: "1".repeat(64), metadata_sha256: "2".repeat(64),
        request_window: { from: "2025-01-01", through: "2025-01-15" } },
    }],
  };
  const inspect = { action: "monitor", operation: "inspect", id: "fred-rrp", history: fred };
  assert.equal(run({ ...inspect, cutoff: "2025-01-08" }).observations.length, 0);
  const fredView = run({ ...inspect, cutoff: "2025-01-09" });
  assert.equal(fredView.observations[0].observation.value, 1.8);
  assert.equal(fredView.display_title, "FRED reverse repos (saved history)");
  assert.equal(fredView.input_digest, "fc0898a90403b7fb4dde83227476a69f0bd8d6320822b58e1b1f1ad0a64874b9");

  const feed = '<?xml version="1.0"?><rss version="2.0"><channel><item><title>Test policy release</title>'
    + '<link>https://www.federalreserve.gov/newsevents/pressreleases/test-release.htm</link>'
    + '<pubDate>Mon, 06 Jan 2025 12:00:00 GMT</pubDate></item></channel></rss>';
  const saved = JSON.parse(finish_releases("null", bytes(envelope("fed-monetary-policy", feed, null)), true));
  assert.equal(saved.added, 1);
  assert.equal(run({ action: "releases", history: saved.history, cutoff: "2025-01-06" }).releases.length, 0);
  assert.equal(run({ action: "releases", history: saved.history }).releases[0].headline.title, "Test policy release");
  const archive = run({ action: "backup", state: { datasets: [], monitoring: [checked.history, fred], news: saved.history } });
  assert.deepEqual(run({ action: "verify_backup", archive }), archive);
});

test("European bank positions recalculate a holder rule and replay the full pair report", () => {
  const input = JSON.parse(readFileSync(new URL("../../examples/eba-june-2025/portfolio-case.json", import.meta.url), "utf8"));
  const kind = "portfolio_overlap";
  const report = run({ action: "scenario", kind });
  assert.deepEqual(report.case, input);
  assert.equal(report.case.input.observed_on, "2025-06-30");
  assert.equal(report.case.input.source.published_on, "2025-12-04");
  assert.equal(report.quality.missing_positions, 7);
  assert.equal(report.pairs.length, report.quality.retained_institutions * (report.quality.retained_institutions - 1) / 2);
  assert.ok(report.pairs.length >= 10);
  assert.equal(report.unwind.instrument, "FR");
  assert.ok(report.system.gross_exposure > 0);
  assert.equal(report.unwind.holders.length, 1);
  assert.ok(Math.abs(report.unwind.gross_exposure - 61301.811423) < 1e-9);
  assert.equal(report.input_sha256, "a6408d162b801d4ce7e31673ab93bcd3de97415e26c29a8d0cb96d736118bbb9");
  assert.deepEqual(run({ action: "replay_scenario", kind, report }), report);
  const { csv } = run({ action: "portfolio_pairs", report });
  assert.match(csv, /signed_cosine/);
  assert.equal(csv.trimEnd().split("\n").length, report.pairs.length + 1);
  const strict = run({ action: "scenario", kind, input,
    settings: { ...input.settings, unwind: { instrument: "FR", minimum_share: 1 } },
  });
  assert.notEqual(report.input_sha256, strict.input_sha256);
  assert.deepEqual(strict.pairs, report.pairs);
  assert.equal(strict.unwind.holders.length, 0);
  assert.equal(strict.unwind.gross_exposure, 0);
  assert.equal(strict.unwind.share_of_instrument, 0);
  strict.pairs[0].signed_cosine = 0.123;
  assert.throws(() => run({ action: "portfolio_pairs", report: strict }), /did not reproduce/);
});

test("the published sterling copy fits five inputs, preserves both receipts and replays", () => {
  const publicCopy = readFileSync(new URL("../../dist/site/public-feeds/sterling-funding.json", import.meta.url));
  const selection = { from: "2018-04-23", through: "2026-10-31", markets: ["united_kingdom"] };
  const [request] = run({ action: "liquidity_plan", selection });
  assert.match(request.url, /SeriesCodes=IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR/);
  const batch = JSON.parse(collect_sterling_copy(JSON.stringify(request.part), publicCopy));
  assert.equal(batch.part.source, "sterling");
  assert.ok(batch.published_copy.through >= batch.part.through);
  assert.ok(Date.parse(batch.published_copy.retrieved_at) <= Date.parse(batch.retrieved_at));
  assert.equal(batch.raw_sha256, JSON.parse(publicCopy).sha256);
  const report = run({ action: "fit_liquidity", input: { selection, batches: [batch] } });
  const [market] = report.markets;
  assert.equal(market.market, "united_kingdom");
  assert.equal(market.features.length, 5);
  assert.equal(market.excluded.find(({ day }) => day === "2023-02-10").reason, "contingency");
  assert.ok(market.sessions.length > 1700);
  assert.ok(market.isolation.scores.length > 1700);
  const pattern = market.patterns.scores.find(({ days }) => days.at(-1) === "2022-09-28");
  assert.ok(pattern);
  assert.ok(market.patterns.fits[pattern.fit].calibration_through < pattern.days[0]);
  assert.deepEqual(run({ action: "replay_liquidity", report }), report);
  const invalid = { ...JSON.parse(publicCopy), sha256: "0".repeat(64) };
  assert.throws(() => collect_sterling_copy(JSON.stringify(request.part), Buffer.from(JSON.stringify(invalid))), /checksum/);
});

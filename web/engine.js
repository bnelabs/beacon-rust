import init, { accept_bank_failures, backtest_pcpi, check_custom_source, collect_liquidity, collect_repo_balances, collect_sterling_copy, collect_training, dispatch, finish_monitor, finish_releases, import_archive, import_csv, import_fed_borrowing, import_filings, parse_bea_workbook, read_outlook_archive, render_report } from "./pkg/beacon_wasm.js";

const ready = init();
self.addEventListener("message", async ({ data: { id, request } }) => {
  try {
    await ready;
    if (request.action === "render_report") {
      const result = render_report(request.format, JSON.stringify(request.result));
      self.postMessage({ id, result }, [result.buffer]);
    } else if (request.action === "backtest_pcpi") {
      self.postMessage({ id, result: JSON.parse(backtest_pcpi(JSON.stringify(request.windows), request.workbook)) });
    } else if (request.action === "read_outlook_archive") {
      const result = read_outlook_archive(JSON.stringify(request.indicator), request.payload);
      self.postMessage({ id, result: JSON.parse(result) });
    } else if (request.action === "check_custom_source") {
      const result = check_custom_source(JSON.stringify(request.options), request.payload);
      self.postMessage({ id, result: JSON.parse(result) });
    } else if (request.action === "collect_liquidity") {
      const collect = request.published ? collect_sterling_copy : collect_liquidity;
      self.postMessage({ id, result: JSON.parse(collect(JSON.stringify(request.part), request.payload)) });
    } else if (request.action === "collect_repo_balances") {
      const result = collect_repo_balances(JSON.stringify(request.feed), JSON.stringify(request.window), request.payload);
      self.postMessage({ id, result: JSON.parse(result) });
    } else if (request.action === "import_fed_borrowing") {
      self.postMessage({ id, result: JSON.parse(import_fed_borrowing(JSON.stringify(request.archive), request.isArchive, request.payload)) });
    } else if (request.action === "collect_training") {
      self.postMessage({ id, result: JSON.parse(collect_training(JSON.stringify(request.choice), request.payload)) });
    } else if (request.action === "finish_monitor") {
      self.postMessage({ id, result: JSON.parse(finish_monitor(JSON.stringify(request.check), request.payload)) });
    } else if (request.action === "finish_releases") {
      self.postMessage({ id, result: JSON.parse(finish_releases(JSON.stringify(request.history), request.payload, request.published)) });
    } else if (request.action === "parse_bea_workbook") {
      self.postMessage({ id, result: JSON.parse(parse_bea_workbook(request.workbook)) });
    } else if (request.action === "import_filings") {
      self.postMessage({ id, result: JSON.parse(import_filings(JSON.stringify(request.options), request.payload)) });
    } else if (request.action === "accept_bank_failures") {
      const result = accept_bank_failures(JSON.stringify(request.history), request.closures, request.bankfind);
      self.postMessage({ id, result: JSON.parse(result) });
    } else if (request.action === "import_csv") {
      const { manifest, observations, exposures, previous } = request;
      self.postMessage({ id, result: JSON.parse(import_csv(manifest, observations, exposures, JSON.stringify(previous))) });
    } else if (request.action === "import_archive") {
      self.postMessage({ id, result: JSON.parse(import_archive(request.kind, request.manifest, request.files, request.options && JSON.stringify(request.options))) });
    } else {
      self.postMessage({ id, result: JSON.parse(dispatch(JSON.stringify(request))) });
    }
  } catch (error) {
    self.postMessage({ id, error: String(error?.message ?? error) });
  }
});

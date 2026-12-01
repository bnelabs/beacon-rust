import { table } from "./table.js";

const get = (id) => document.getElementById("forecast-" + id);
const unitFormat = new Intl.NumberFormat("en-US", { maximumFractionDigits: 4 });
const decimal = (value) => value == null ? "—" : unitFormat.format(value);
const labels = {
  last_value: "Last value",
  year_earlier: "Same month last year",
  previous_value_fit: "Fit to the previous value (AR(1))",
  median_change: "Recent median change",
};
function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

export function forecastChecks({ run, perform, download }) {
  let report;
  const file = get("file");
  const useWorkbook = () => file.files[0]?.name.toLowerCase().endsWith(".xlsx");
  file.addEventListener("change", () => {
    const workbook = useWorkbook();
    get("windows").hidden = !!file.files.length && !workbook;
    get("windows").querySelectorAll("input").forEach((input) => { input.disabled = !workbook; });
  });
  get("form").addEventListener("submit", (event) => {
    event.preventDefault();
    get("result").hidden = true;
    report = undefined;
    void perform("forecast-status", "Reading historical archives and checking the later dates…", async () => {
      const selected = file.files[0];
      if (!selected || selected.size > 16 * 1024 * 1024) throw new Error("Choose a workbook or prepared JSON file under 16 MiB.");
      if (useWorkbook()) {
        const windows = Object.fromEntries(["calibration-from", "calibration-through", "evaluation-from", "evaluation-through"]
          .map((id) => [id.replace("-", "_"), get(id).value + "-01"]));
        const workbook = new Uint8Array(await selected.arrayBuffer());
        report = await run({ action: "backtest_pcpi", windows, workbook }, [workbook.buffer]);
      } else {
        const prepared = JSON.parse(await selected.text());
        report = await run({ action: "backtest_forecast", input: prepared });
      }
      show(report);
      return "Compared four methods on the same dates.";
    }, event.submitter);
  });

  function show(result) {
    const { series, source_sha256, collected_at } = result.input;
    const unit = series.unit === "index" ? "index points" : series.unit.replaceAll("_", " ");
    const evidence = (interval) => interval
      ? decimal(interval.mean_difference) + " [" + decimal(interval.lower_95) + ", " + decimal(interval.upper_95) + "]"
      : "Reference";
    const columns = ["Method", "Average error (" + unit + ")", "Inside its range", "Range width"];
    const display = (row) => [labels[row.method], decimal(row.mean_absolute_error),
      decimal(row.range_coverage * 100) + "%", decimal(row.mean_range_width)];
    get("summary").replaceChildren(
      text("p", result.evaluation_cases.length + " later months checked · " + result.calibration_cases.length
        + " earlier months used to set ranges · " + result.exclusions.length + " excluded."),
      table("Prediction error and range coverage", columns,
        result.metrics.filter(({ method }) => method !== "previous_value_fit").map(display)),
    );
    get("proof").replaceChildren(
      text("p", series.provider + " · " + series.series_key + " · archived file received " + collected_at),
      text("p", "Source checksum " + source_sha256),
      text("p", "Comparison checksum " + result.input_sha256),
      table("All monthly benchmark results", columns, result.metrics.map(display)),
      table("Difference in absolute error (95% interval)", ["Method", "Compared with last value", "Compared with AR(1)"],
        result.metrics.map((row) => [labels[row.method], evidence(row.difference_vs_last_value),
          evidence(row.difference_vs_previous_value)])),
    );
    if (result.exclusions.length) {
      get("proof").append(table("Excluded months", ["Month", "Reason"], result.exclusions.map(({ origin_month, reason }) =>
        [origin_month, reason.replaceAll("_", " ")])));
    }
    get("result").hidden = false;
  }

  get("save").addEventListener("click", () => {
    if (report) download("beacon-monthly-forecast-check.json", JSON.stringify(report, null, 2), "application/json");
  });
}

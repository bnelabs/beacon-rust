import { providerBytes } from "./provider.js";
import { table } from "./table.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (id) => document.getElementById("training-" + id);
const number = new Intl.NumberFormat("en-US", { maximumSignificantDigits: 7 });
const timestamp = new Intl.DateTimeFormat("en-US", { dateStyle: "medium", timeStyle: "short", timeZone: "UTC" });
const units = {
  index: "index points", index_1982_84: "index points (1982–84 = 100)",
  percent: "percent", percentage_points: "percentage points", basis_points: "basis points",
  usd_billions: "billion USD", ratio: "ratio", count: "count",
};
const month = (value) => value.slice(0, 7);
const seriesId = ({ provider, series_key }) => provider + "\u0000" + series_key;

function item(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}

function sourceAddress() {
  const address = new URL(get("url").value.trim());
  if (address.protocol !== "https:" || address.username || address.password || address.hash) {
    throw new Error("Enter an HTTPS CSV address without a login or a page fragment.");
  }
  return address;
}

export function monthlyTraining({ run, perform, download, currentWorkspace }) {
  const selector = get("source");
  let sources;
  let input;
  let output;
  let savedFits = [];

  function title(series) {
    return sources?.find(({ source_url }) => source_url === series.source)?.title ?? series.series_key;
  }

  function updateSource() {
    const local = selector.value === "local";
    const remote = selector.value === "https_csv";
    get("custom").hidden = !(local || remote);
    get("custom").disabled = !(local || remote);
    get("local-label").hidden = !local;
    get("local").disabled = !local;
    get("url-label").hidden = !remote;
    get("url").disabled = !remote;
    const official = sources?.find(({ id }) => id === selector.value);
    const link = get("provider-link");
    link.hidden = !official;
    if (official) link.href = official.source_url;
    else link.removeAttribute("href");
  }

  function showInput() {
    get("receipt").hidden = !input;
    if (!input) return;
    const { observations, series, collected_at, source_sha256 } = input;
    const first = month(observations[0].month);
    const last = month(observations.at(-1).month);
    const offset = (value) => Number(value.slice(0, 4)) * 12 + Number(value.slice(5));
    const months = offset(last) - offset(first) + 1;
    const values = observations.filter((record) => record.value !== null).length;
    get("preview").textContent = title(series) + " · " + first + " to " + last + " · "
      + values + " monthly values · " + (months - values) + " missing.";
    get("source-proof").replaceChildren(
      item("p", series.provider + " · " + series.series_key + " · " + (units[series.unit] ?? series.unit)),
      item("p", "Collected " + timestamp.format(new Date(collected_at)) + " UTC"),
      item("p", "Source checksum " + source_sha256),
    );
  }

  function showSaved() {
    get("saved").hidden = savedFits.length === 0;
    get("saved-pick").replaceChildren(...savedFits.map((fit, index) =>
      new Option(title(fit.input.series) + " · fitted through " + month(fit.train_through), String(index))));
  }

  function showFit(report) {
    output = report;
    const unit = units[report.input.series.unit] ?? report.input.series.unit;
    const errorUnit = report.input.series.unit === "percent" ? "percentage points" : unit;
    const errors = report.mean_absolute_errors;
    get("summary").textContent = title(report.input.series) + " · Trained on "
      + report.training_pairs + " adjacent month pairs through " + month(report.train_through) + ". Checked "
      + report.checked.length + " of " + report.holdout_months + " later months through " + month(report.holdout_through) + ".";
    get("errors").replaceChildren(table("Average error on the same months", ["Method", "Average error (" + errorUnit + ")"], [
      ["Fitted model (AR(1))", number.format(errors.previous_value_fit)],
      ["Use last month’s value", number.format(errors.last_value)],
      ["Use the value from a year earlier", number.format(errors.year_earlier)],
    ]));
    const { previous_mean, next_mean, slope } = report.fit;
    get("proof").replaceChildren(
      item("p", "Training started " + month(report.train_from) + " · " + report.recipe),
      item("p", "Model slope " + number.format(slope) + " · previous-value mean " + number.format(previous_mean)
        + " · following-value mean " + number.format(next_mean)),
      item("p", "Fit input checksum " + report.input_sha256),
      item("p", report.excluded_months.length
        ? "Months with missing inputs or values " + report.excluded_months.map(month).join(", ") + "."
        : "Every selected month had the observations needed for the comparison."),
      table("Predictions and observed values", ["Month", "Observed", "Fitted model", "Last month", "A year earlier"],
        report.checked.map((row) => [month(row.month), number.format(row.observed), number.format(row.previous_value_fit),
          number.format(row.last_value), number.format(row.year_earlier)])),
    );
    get("result").hidden = false;
  }

  selector.addEventListener("change", updateSource);
  get("source-form").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    const chosen = selector.value;
    void perform("training-source-status", "Collecting and checking monthly data…", async () => {
      let choice;
      let payload;
      if (chosen === "local" || chosen === "https_csv") {
        choice = { kind: "csv", name: get("name").value.trim(), unit: get("unit").value, source: "Local CSV selected in BEACON" };
        if (!choice.name) throw new Error("Enter a series name.");
        if (chosen === "local") {
          const file = get("local").files[0];
          if (!file || file.size > 512 * 1024) throw new Error("Choose a CSV under 512 KiB.");
          payload = new Uint8Array(await file.arrayBuffer());
        } else {
          const address = sourceAddress();
          choice.source = address.origin;
          payload = await providerBytes(address.href, { accept: "text/csv, text/plain" });
        }
      } else {
        const official = (await run({ action: "training_sources" })).find(({ id }) => id === chosen);
        if (!official) throw new Error("Choose a source from the list.");
        choice = { kind: "bls", id: chosen };
        payload = await providerBytes(official.request_url, { accept: "application/json" });
      }
      const collected = await run({ action: "collect_training", choice, payload }, [payload.buffer]);
      await updateWorkspace(workspace, (_state, record) => { record.training_input = collected; });
      if (workspace !== currentWorkspace()) return;
      input = collected;
      showInput();
      output = undefined;
      get("result").hidden = true;
      get("status").textContent = "";
      get("holdout").focus();
      return "Data checked and saved in this workspace.";
    }, event.submitter);
  });

  get("fit-form").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    const selected = input;
    const holdout_months = Number(get("holdout").value);
    void perform("training-status", "Fitting the model and checking later months…", async () => {
      if (!selected) throw new Error("Collect monthly data before training.");
      const report = await run({ action: "train_monthly", input: selected, holdout_months });
      const key = seriesId(report.input.series);
      const fits = await updateWorkspace(workspace, (_state, record) => {
        const others = (record.monthly_fits ?? []).filter((fit) => seriesId(fit.input.series) !== key);
        record.monthly_fits = [report, ...others];
        return record.monthly_fits;
      });
      if (workspace !== currentWorkspace()) return;
      savedFits = fits;
      showSaved();
      if (input === selected) showFit(report);
      return "Fit saved. Open its results to compare the average errors.";
    }, event.submitter);
  });

  get("save").addEventListener("click", () => {
    if (output) download("beacon-monthly-fit.json", JSON.stringify(output, null, 2), "application/json");
  });
  get("saved-open").addEventListener("click", ({ target }) => {
    const report = savedFits[Number(get("saved-pick").value)];
    if (!report) return;
    const workspace = currentWorkspace();
    void perform("training-status", "Replaying the saved model…", async () => {
      const verified = await run({ action: "replay_monthly_fit", report });
      if (workspace !== currentWorkspace()) return;
      showFit(verified);
      return "Saved model reproduced from its original data and settings.";
    }, target);
  });

  return {
    async open() {
      const workspace = currentWorkspace();
      try {
        if (!sources) {
          sources = await run({ action: "training_sources" });
          selector.replaceChildren(...sources.map(({ title, id }) => new Option(title, id)),
            new Option("My monthly CSV file", "local"), new Option("My HTTPS CSV source", "https_csv"));
          updateSource();
          get("collect").disabled = false;
        }
        const record = await readWorkspace(workspace);
        if (workspace !== currentWorkspace()) return;
        input = record.training_input;
        savedFits = record.monthly_fits ?? [];
        showInput();
        showSaved();
      } catch (error) {
        get("source-status").textContent = error.message;
        get("source-status").classList.add("error");
      }
    },
    clear() {
      input = undefined;
      output = undefined;
      savedFits = [];
      showInput();
      showSaved();
      get("result").hidden = true;
      get("status").textContent = "";
      get("source-status").textContent = "";
      get("local").value = "";
      get("url").value = "";
      get("name").value = "";
    },
  };
}

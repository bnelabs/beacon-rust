import { toolJson } from "./calculation-tools.js";
import { graph } from "./outlook.js";
import { table } from "./table.js";
import { readWorkspace } from "./workspace.js";

const get = (id) => document.getElementById("monthly-" + id);
const workbookNames = ["production", "housing", "payrolls"];
const dateFields = ["first", "cal-start", "cal-end", "eval-start", "eval-end"];
const methods = ["No change", "Same month last year", "Previous change", "Typical recent change", "Boosted trees"];
const candidate = methods.length - 1;
const month = (date) => date.slice(0, 7);
const number = (value) => value.toFixed(3);

function text(tag, value) {
  const element = document.createElement(tag);
  element.textContent = value;
  return element;
}

function disclosure(label) {
  const details = document.createElement("details");
  details.append(text("summary", label));
  return details;
}

const reasonText = {
  missing_outcome: "The next release was unavailable",
  missing_season: "The year-earlier comparison was unavailable",
  insufficient_history: "Too few earlier examples",
};

export function monthlyWorkbench({ run, perform, download, currentWorkspace }) {
  let report;
  let sources = [];
  let working = false;
  const observer = new ResizeObserver(() => {
    const chart = get("summary").querySelector("canvas");
    if (chart && report) graph(chart, report.evaluation, candidate);
  });

  async function work(message, operation, control) {
    if (working) return;
    working = true;
    try { await perform("monthly-status", message, operation, control); }
    finally { working = false; }
  }

  function render(result) {
    report = result;
    const target = result.sources.find(({ id }) => id === result.input.target)?.name;
    const section = get("summary");
    observer.disconnect();
    section.replaceChildren(text("h2", target),
      text("p", result.evaluation.length + " evaluation months · " + result.calibration.length
        + " range setting months · " + result.excluded.length + " excluded"));
    const model = result.metrics[candidate];
    if (model) {
      const headline = text("p", "Boosted trees averaged " + number(model.mean_absolute_error)
        + " error in " + result.forecast_unit + ". " + model.covered + " of " + result.evaluation.length
        + " observations fell in the forecast range.");
      headline.className = "outlook-lead";
      const canvas = document.createElement("canvas");
      canvas.className = "outlook-chart";
      canvas.setAttribute("role", "img");
      canvas.setAttribute("aria-label", "Observed change and boosted tree forecast");
      const legend = text("p", "");
      legend.className = "outlook-legend";
      legend.append(text("span", "Observed"), text("span", "Boosted trees"),
        text("span", month(result.evaluation[0].origin) + " to " + month(result.evaluation.at(-1).origin)));
      section.append(headline, text("p", result.retrospective_pass
        ? "Met the historical requirements. A future test is still needed."
        : "Below the preset standard for this historical comparison."),
      canvas, legend, table("Results on the same later months", ["Method", "Avg. error", "Inside range", "Width"],
        result.metrics.map((row) => [methods[row.method], number(row.mean_absolute_error),
          row.covered + "\u00a0/\u00a0" + result.evaluation.length, number(2 * row.range_half_width)])));
      observer.observe(canvas);
    } else {
      section.append(text("p", "The selected history did not supply 24 range setting months and 48 evaluation months with enough earlier examples."));
    }

    if (result.evaluation.length) {
      const inspect = disclosure("Inspect an evaluation month");
      const selector = document.createElement("select");
      selector.setAttribute("aria-label", "Evaluation month");
      result.evaluation.forEach(({ origin }, index) => selector.add(new Option(month(origin), index)));
      selector.value = result.evaluation.length - 1;
      const date = text("label", "Evaluation month");
      date.append(selector);
      const proof = document.createElement("div");
      const describe = () => {
        const row = result.evaluation[Number(selector.value)];
        proof.replaceChildren(text("p", "Observed " + number(row.observed) + " · Boosted trees " + number(row.predictions[candidate])),
          text("p", row.training_cases + " earlier cases · Latest training outcome known by " + row.latest_training_label.slice(0, 10)),
          text("p", "Observed outcome checked by " + row.outcome_known_by.slice(0, 10)),
          table("Signals used by the trees", ["Source", "One month", "Three months", "Splits"], result.sources.map((source, index) =>
            [source.name, number(row.features[index * 2]), number(row.features[index * 2 + 1]),
              String(row.splits[index * 2] + row.splits[index * 2 + 1])])));
      };
      selector.addEventListener("change", describe);
      describe();
      inspect.append(date, proof);
      section.append(inspect);
    }
    const evidence = disclosure("Source coverage, missing dates and uncertainty");
    evidence.append(table("Complete signal months", ["Source", "With both signals", "Examined"],
      result.sources.map((source) => [source.name, source.complete_months, source.examined_months])));
    if (result.comparisons.length) {
      evidence.append(table("Paired differences in error", ["Comparison", "Average difference", "95% interval"],
        result.comparisons.map((row) => [methods[row.reference], number(row.mean_difference),
          number(row.lower_95) + " to " + number(row.upper_95)])));
    }
    if (result.excluded.length) {
      evidence.append(table("Unscored months", ["Month", "Reason"], result.excluded.map(({ origin, reason }) =>
        [month(origin), reason.kind === "missing_signals" ? "Missing signals from " + reason.sources.join(", ")
          : reasonText[reason.kind]])));
    }
    const digest = text("p", "Input SHA-256 " + result.input_sha256);
    digest.className = "outlook-checksum";
    evidence.append(digest);
    section.append(evidence);
    get("result").hidden = false;
  }

  function renderChoices() {
    const id = get("target").value;
    const previous = new Set(Array.from(get("signals").querySelectorAll("input:checked"), (field) => field.value));
    get("signals").replaceChildren(...sources.filter(({ source }) => source.id !== id).map(({ source }) => {
      const label = document.createElement("label");
      const input = document.createElement("input");
      input.type = "checkbox";
      input.value = source.id;
      input.checked = previous.has(source.id);
      label.append(input, " " + source.title);
      return label;
    }));
  }

  function clear() {
    report = undefined;
    sources = [];
    observer.disconnect();
    get("result").hidden = true;
    get("saved").hidden = true;
    get("no-feeds").hidden = false;
  }

  get("target").addEventListener("change", renderChoices);
  get("reference").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    const files = workbookNames.map((indicator) => get(indicator).files[0]);
    void work("Reading the original releases…", async () => {
      const archives = [];
      for (const [index, file] of files.entries()) {
        if (!file || file.size > 5 * 1024 * 1024) throw new Error("Choose three original workbooks under 5 MiB each.");
        const payload = new Uint8Array(await file.arrayBuffer());
        archives.push(await run({ action: "read_outlook_archive", indicator: workbookNames[index], payload }, [payload.buffer]));
      }
      get("status").textContent = "Fitting and scoring the monthly forecasts…";
      const result = await run({ action: "monthly_reference", archives });
      if (workspace === currentWorkspace()) render(result);
      return "Monthly forecast check is ready.";
    }, event.submitter);
  });

  get("saved").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    const target = get("target").value;
    const companions = Array.from(get("signals").querySelectorAll("input:checked"), (field) => field.value);
    const months = dateFields.map((field) => get(field).value);
    void work("Aligning saved sources by the dates they were checked…", async () => {
      if (companions.length < 1 || companions.length > 7) throw new Error("Choose one to seven companion sources.");
      const { state } = await readWorkspace(workspace);
      const selected = new Set([target, ...companions]);
      const histories = (state.custom_sources ?? []).filter(({ source }) => selected.has(source.id));
      if (histories.length !== selected.size) throw new Error("A selected source has changed. Reopen the workbench.");
      const result = await run({ action: "monthly_saved", histories, target, months });
      if (workspace === currentWorkspace()) render(result);
      return "Monthly forecast check is ready.";
    }, event.submitter);
  });

  get("replay").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    const file = get("report").files[0];
    void work("Replaying the monthly forecast…", async () => {
      if (!file || file.size > 32 * 1024 * 1024) throw new Error("Choose a saved monthly report under 32 MiB.");
      const result = await run({ action: "replay_monthly_forecast", report: JSON.parse(await file.text()) });
      if (workspace === currentWorkspace()) render(result);
      return "The monthly forecast reproduced exactly.";
    }, event.submitter);
  });

  get("save").addEventListener("click", () => {
    if (report) download("beacon-monthly-forecast.json", JSON.stringify(report), "application/json");
  });
  get("inputs").addEventListener("click", () => {
    if (report) download("beacon-monthly-inputs.json", JSON.stringify(report.input), "application/json");
  });

  if (document.modelContext?.registerTool) {
    const tool = {
      name: "beacon_fit_monthly_forecast",
      description: "Fit and compare a monthly forecast using explicitly supplied workbench inputs. Returns method errors, matched dates and input checksums.",
      inputSchema: {
        type: "object", additionalProperties: false, required: ["input_json"],
        properties: { input_json: { type: "string" } },
      },
      async execute({ input_json }) {
        const input = toolJson(input_json, "monthly forecast inputs");
        const summary = await run({ action: "monthly_summary", input });
        return { content: [{ type: "text", text: JSON.stringify(summary) }] };
      },
    };
    try { Promise.resolve(document.modelContext.registerTool(tool)).catch(() => {}); } catch { /* Optional browser feature */ }
  }

  return {
    open() {
      void work("", async () => {
        const workspace = currentWorkspace();
        const { state } = await readWorkspace(workspace);
        if (workspace !== currentWorkspace()) return;
        sources = state.custom_sources ?? [];
        const old = get("target").value;
        get("target").replaceChildren(...sources.map(({ source }) => new Option(source.title, source.id)));
        if (sources.some(({ source }) => source.id === old)) get("target").value = old;
        renderChoices();
        get("no-feeds").hidden = sources.length >= 2;
        get("saved").hidden = sources.length < 2;
      });
    },
    clear,
  };
}

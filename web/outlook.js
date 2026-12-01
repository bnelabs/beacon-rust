import { table } from "./table.js";

const get = (id) => document.getElementById("outlook-" + id);
const indicators = {
  production: "Industrial production",
  housing: "Housing starts",
  payrolls: "Payroll employment",
};
const methods = [
  "Last level", "Same months last year", "Previous change",
  "Typical recent change", "Similar earlier conditions",
];
const candidate = methods.length - 1;
const amount = (value) => value.toFixed(3);
const month = (value) => value.slice(0, 7);
const reasons = {
  missing_features: "A recent growth signal was unavailable",
  missing_outcome: "The scheduled later value was unavailable",
  missing_season: "The year-earlier comparison was unavailable",
  insufficient_training: "Too few earlier observations for comparison",
};

function text(tag, value, className) {
  const item = document.createElement(tag);
  if (value !== undefined) item.textContent = value;
  if (className) item.className = className;
  return item;
}

export function graph(canvas, rows, method = candidate) {
  const width = canvas.clientWidth;
  if (!width || !rows.length) return;
  const height = canvas.clientHeight;
  const scale = Math.min(devicePixelRatio || 1, 2);
  canvas.width = width * scale;
  canvas.height = height * scale;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.scale(scale, scale);
  const numbers = rows.flatMap((row) => [row.observed, row.predictions[method]]);
  const lo = Math.min(0, ...numbers);
  const hi = Math.max(0, ...numbers);
  const times = rows.map((row) => Date.parse(row.origin));
  const first = times[0];
  const elapsed = times.at(-1) - first || 1;
  ctx.fillStyle = "#526260";
  ctx.font = "11px system-ui";
  ctx.textAlign = "right";
  const ticks = [...new Set([hi, 0, lo].map((value) => Number(value.toFixed(1))))];
  const left = Math.ceil(Math.max(...ticks.map((tick) => ctx.measureText(String(tick)).width))) + 9;
  const x = (index) => left + (width - left - 9) * (times[index] - first) / elapsed;
  const y = (value) => height - 17 - (height - 30) * (value - lo) / Math.max(0.1, hi - lo);
  for (const tick of ticks) {
    ctx.strokeStyle = "#d8dedb";
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(left, y(tick));
    ctx.lineTo(width - 9, y(tick));
    ctx.stroke();
    ctx.fillText(String(tick), left - 4, y(tick) + 4);
  }
  for (const [color, value] of [
    ["#182733", (row) => row.observed],
    ["#237469", (row) => row.predictions[method]],
  ]) {
    ctx.strokeStyle = color;
    ctx.lineWidth = 1.7;
    ctx.beginPath();
    for (let i = 0; i < rows.length; i++) {
      const point = [x(i), y(value(rows[i]))];
      if (i === 0 || times[i] - times[i - 1] > 31 * 86400000) ctx.moveTo(...point);
      else ctx.lineTo(...point);
    }
    ctx.stroke();
  }
}

export function outlookStudy({ run, perform, download }) {
  let report;
  let working = false;
  const observer = new ResizeObserver(() => {
    const canvas = get("summary").querySelector("canvas");
    if (canvas && report) graph(canvas, selected().evaluation);
  });
  const selected = () => report.sections[Number(get("selection").value)];

  function render() {
    const section = selected();
    const summary = get("summary");
    observer.disconnect();
    summary.replaceChildren(text("p", section.evaluation.length + " later dates · " +
      section.calibration.length + " earlier range checks · " + section.exclusions.length + " excluded"));
    if (!section.metrics.length) {
      summary.append(text("p", "This selection needs at least 24 earlier range checks and 48 later dates."));
      return;
    }
    const estimate = section.metrics[candidate];
    const title = text("p", "Similar earlier conditions had an average error of " +
      amount(estimate.mean_absolute_error) + " log percent. " + estimate.covered + " of " +
      section.evaluation.length + " later values fell inside its forecast range.");
    title.className = "outlook-lead";
    const chart = text("canvas", "", "outlook-chart");
    chart.setAttribute("role", "img");
    chart.setAttribute("aria-label", "Observed growth and the forecast from similar earlier conditions");
    const legend = text("p", undefined, "outlook-legend");
    legend.append(text("span", "Observed"), text("span", "Similar earlier conditions"),
      text("span", month(section.evaluation[0].origin) + " to " + month(section.evaluation.at(-1).origin)));
    summary.append(title, text("p", "Use the same growth units for error and range width. A smaller error is better.", "quiet"),
      chart, legend, table("Results on the same later dates", ["Method", "Avg. error", "Inside range", "Width"],
        section.metrics.map((metric) => [methods[metric.method], amount(metric.mean_absolute_error),
          metric.covered + " / " + section.evaluation.length, amount(2 * metric.range_half_width)])));
    observer.observe(chart);
    summary.append(text("p", section.retrospective_pass
      ? "The candidate met the preset error and coverage thresholds for this historical comparison."
      : "The candidate fell short of the preset error or coverage thresholds in this comparison."));
    const inspect = text("details");
    const picker = text("select");
    section.evaluation.forEach((row, i) => picker.add(new Option(month(row.origin), String(i))));
    picker.value = String(section.evaluation.length - 1);
    const field = text("label", "Forecast month");
    field.append(picker);
    const receipt = text("div");
    const describe = () => {
      const row = section.evaluation[Number(picker.value)];
      receipt.replaceChildren(text("p", "Observed " + amount(row.observed) + " · Forecast " + amount(row.predictions[candidate]) +
        " · Outcome archive " + month(row.outcome_archive)),
      text("p", row.fitting_cases + " earlier examples · Most recent training outcome available by " + month(row.latest_training_release)),
      text("p", "Matched months " + row.matched_origins.map(month).join(", ")));
    };
    picker.addEventListener("change", describe);
    describe();
    inspect.append(text("summary", "Inspect a forecast month"), field, receipt);
    summary.append(inspect);

    const checks = text("details");
    checks.append(text("summary", "Uncertainty, missing dates and sources"));
    if (section.comparisons.length) {
      checks.append(table("Error difference with 95% intervals", ["Comparison", "Difference", "Lower", "Upper"],
        section.comparisons.map((row) => [methods[row.reference], amount(row.mean_difference), amount(row.lower_95), amount(row.upper_95)])));
    }
    if (section.exclusions.length) {
      checks.append(table("Unscored dates", ["Month", "Reason"],
        section.exclusions.map((row) => [month(row.origin), reasons[row.reason]])));
    }
    for (const archive of report.input.archives) {
      checks.append(text("p", indicators[archive.indicator] + " · " + archive.vintages.length +
        " archive months · received " + archive.acquired_at + " · SHA-256 " + archive.workbook_sha256, "outlook-checksum"));
    }
    checks.append(text("p", "Recipe " + report.recipe + " · Input SHA-256 " + report.input_sha256, "outlook-checksum"));
    summary.append(checks);
  }

  function show(next) {
    report = next;
    const selection = get("selection");
    selection.replaceChildren(...report.sections.map((section, i) =>
      new Option(indicators[section.indicator] + " · " + section.horizon + (section.horizon === 1 ? " month" : " months"), String(i))));
    get("result").hidden = false;
    render();
  }

  async function work(expected, operation, control) {
    if (working) return;
    working = true;
    try { await perform("outlook-status", expected, operation, control); }
    finally { working = false; }
  }

  get("form").addEventListener("submit", (event) => {
    event.preventDefault();
    const selected = Object.entries(indicators).map(([indicator, name]) =>
      ({ indicator, name, file: get(indicator).files[0] }));
    void work("Checking the archived workbooks…", async () => {
      const archives = [];
      for (const { indicator, name, file } of selected) {
        if (!file || file.size > 5 * 1024 * 1024) throw Error("Choose the " + name.toLowerCase() + " workbook under 5 MiB.");
        get("status").textContent = "Reading " + name.toLowerCase() + "…";
        const payload = new Uint8Array(await file.arrayBuffer());
        archives.push(await run({ action: "read_outlook_archive", indicator, payload }, [payload.buffer]));
      }
      get("status").textContent = "Fitting on earlier releases and checking later months…";
      show(await run({ action: "outlook_study", input: { schema_version: 1, archives } }));
      return "Forecast study is ready.";
    }, event.submitter);
  });

  get("replay-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void work("Replaying the forecast study…", async () => {
      const file = get("file").files[0];
      if (!file || file.size > 4 * 1024 * 1024) throw Error("Choose a saved forecast study under 4 MiB.");
      show(await run({ action: "replay_outlook_study", report: JSON.parse(await file.text()) }));
      return "The forecast study reproduced exactly.";
    }, event.submitter);
  });
  get("selection").addEventListener("change", render);
  get("save").addEventListener("click", () => download("beacon-forecast-study.json", JSON.stringify(report), "application/json"));
  get("inputs").addEventListener("click", () => download("beacon-forecast-input.json", JSON.stringify(report.input), "application/json"));
}

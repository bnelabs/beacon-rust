import { showMap } from "./liquidity.js";
import { landOutlines } from "./network.js";
import { table } from "./table.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (name) => document.getElementById("weekly-" + name);
const methods = {
  repo_rate: "Repo-rate rule",
  fed_borrowing: "Fed borrowing rule",
  funding_markets: "Funding markets",
  joint_funding: "Markets and Fed borrowing",
};
const summaryMethods = ["Repo rate", "Fed borrowing", "Market signals", "Combined"];
const reasons = {
  weekly_cutoff_pending: "Weekly review time still ahead",
  missing_fed_release: "Fed release missing",
  fed_release_after_cutoff: "Fed release came after the weekly check",
  prior_fed_week_unavailable: "Previous Fed week unavailable by the cutoff",
  too_few_market_sessions: "Fewer than three complete market sessions",
  too_few_earlier_weeks: "Earlier fitting period incomplete",
};
const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 4 });

function node(tag, message) {
  const element = document.createElement(tag);
  element.textContent = message;
  return element;
}

async function readJson(input, maximum) {
  const file = input.files[0];
  if (!file) return;
  if (file.size > maximum * 1024 * 1024) throw new Error("Choose a JSON file of at most " + maximum + " MiB.");
  return JSON.parse(await file.text());
}

export function weeklyFunding({ run, download, currentWorkspace }) {
  const form = get("form");
  const button = get("run");
  const load = get("load");
  const marketFile = get("market-file");
  const creditFile = get("credit-file");
  const select = get("week");
  const canvas = get("map");
  let revision = 0;
  let working = false;
  let report;
  let outlines;

  function status(message, error = false) {
    get("status").textContent = message;
    get("status").classList.toggle("error", error);
  }

  function selected() {
    return report?.weeks.find(({ wednesday }) => wednesday === select.value);
  }

  function draw() {
    const week = selected();
    if (outlines && week) showMap(canvas, outlines, [{ market: "us", session: week.scores.find(({ method }) => method === "joint_funding") }]);
  }

  function inspect() {
    const week = selected();
    if (!week) return;
    get("week-result").replaceChildren(
      node("p", "Checked " + week.checked_at + " · " + week.market_days.length + " complete trading days"),
      node("p", "Fed borrowing changed by " + number.format(week.borrowing.week_change_usd_millions)
        + " million US dollars. The balance was public by " + week.borrowing.public_by + "."),
      table("Weekly scores", ["Method", "Outcome", "Score", "Alert above"], week.scores.map(
        ({ method, alert, score, alert_above }) => [methods[method], alert ? "Flagged" : "Within range", number.format(score), number.format(alert_above)],
      )),
      node("p", "Fitting " + week.training_from + " to " + week.training_through
        + " · Setting alert levels " + week.calibration_from + " to " + week.calibration_through),
    );
    draw();
  }

  function summary(title, windows) {
    return table(title, ["Window", "Weeks scored", ...summaryMethods], windows.filter(({ eligible }) => eligible > 0).map(
      ({ label, scored, eligible, methods: scores }) => [label, scored + " of " + eligible,
        ...scores.map(({ weeks_alerted }) => weeks_alerted + " flagged")],
    ));
  }

  function render(next) {
    report = next;
    get("result").hidden = false;
    get("coverage").textContent = next.weeks.length + " weeks scored · " + next.unavailable.length + " unavailable.";
    get("periods").replaceChildren(summary("Alerts by review period", next.periods));
    const episodes = next.episodes.filter(({ eligible }) => eligible > 0);
    const checks = node("p", "Input SHA-256 " + next.input_sha256);
    checks.className = "quiet liquidity-hash";
    const sources = node("p", "");
    for (const episode of episodes) {
      const link = node("a", episode.label);
      link.href = episode.source;
      sources.append(link);
    }
    const terms = node("a", "New York Fed data terms");
    terms.href = "https://www.newyorkfed.org/privacy/termsofuse.html";
    sources.append(terms);
    get("details").replaceChildren(
      summary("Alerts in documented windows", episodes),
      table("First alerts in documented windows (UTC)", ["Window", ...summaryMethods], episodes.map(
        ({ label, methods: scores }) => [label, ...scores.map(({ first_alert }) => first_alert ?? "—")],
      )),
      table("Weeks without a score", ["Wednesday", "Reason"], next.unavailable.map(({ wednesday, reason }) => [wednesday, reasons[reason]])),
      sources,
      checks,
    );
    get("selected").hidden = !next.weeks.length;
    select.replaceChildren(...next.weeks.slice().reverse().map(({ wednesday }) => new Option(wednesday, wednesday)));
    inspect();
    if (!outlines && next.weeks.length) void landOutlines().then((result) => { outlines = result; draw(); }).catch(() => {});
  }

  async function calculate(operation) {
    if (working) return;
    const request = ++revision;
    const workspace = currentWorkspace();
    working = button.disabled = load.disabled = true;
    status("Checking the sources and comparing earlier weeks…");
    try {
      const checked = await operation(workspace);
      if (request !== revision) return;
      render(checked);
      await updateWorkspace(workspace, (_state, record) => { record.weekly_funding = checked; });
      if (request === revision) status("Weekly comparison checked and saved in this workspace.");
    } catch (error) {
      if (request === revision) status(error.message, true);
    } finally {
      if (request === revision) working = button.disabled = load.disabled = false;
    }
  }

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void calculate(async (workspace) => {
      const record = await readWorkspace(workspace);
      const funding = await readJson(marketFile, 32) ?? record.liquidity_report;
      const borrowing = await readJson(creditFile, 1) ?? record.fed_borrowing;
      if (!funding || !borrowing) throw new Error("Choose a US funding report and a dated Fed borrowing archive.");
      return run({ action: "compare_weekly_funding", funding, borrowing });
    });
  });
  load.addEventListener("change", () => {
    if (!load.files.length) return;
    void calculate(async () => {
      try { return run({ action: "replay_weekly_funding", report: await readJson(load, 32) }); }
      finally { load.value = ""; }
    });
  });
  select.addEventListener("change", inspect);
  get("save").addEventListener("click", () => {
    if (report) download("beacon-weekly-funding.json", JSON.stringify(report), "application/json");
  });
  if (typeof ResizeObserver === "function") new ResizeObserver(draw).observe(canvas);

  return {
    async open() {
      if (report || working) return;
      const request = ++revision;
      try {
        const { weekly_funding } = await readWorkspace(currentWorkspace());
        if (!weekly_funding || request !== revision) return;
        const checked = await run({ action: "replay_weekly_funding", report: weekly_funding });
        if (request === revision) render(checked);
      } catch (error) {
        if (request === revision) status(error.message, true);
      }
    },
    clear() {
      revision++;
      report = undefined;
      working = button.disabled = load.disabled = false;
      marketFile.value = creditFile.value = load.value = "";
      get("result").hidden = true;
      status("");
    },
  };
}

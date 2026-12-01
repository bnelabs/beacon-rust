import { landOutlines } from "./network.js";
import { providerBytes } from "./provider.js";
import { table } from "./table.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (name) => document.getElementById("liquidity-" + name);
const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });
const names = { us: "United States", euro_area: "Euro area", united_kingdom: "United Kingdom" };
const anchors = { us: [-99, 40], euro_area: [11, 49], united_kingdom: [-2.5, 54] };
const sterlingCopy = "./public-feeds/sterling-funding.json";
const sources = {
  us_secured: "New York Fed · Secured",
  us_unsecured: "New York Fed · Unsecured",
  euro_funding: "ECB · Euro short-term rate",
  euro_policy: "ECB · Deposit facility",
  sterling: "Bank of England · Sterling overnight funding",
};
export const fundingInputs = {
  type: "object",
  properties: {
    from: { type: "string", description: "First collection date, in YYYY-MM-DD." },
    through: { type: "string", description: "Last collection date, in YYYY-MM-DD." },
    markets: { type: "array", items: { type: "string", enum: Object.keys(names) }, minItems: 1, maxItems: 3, uniqueItems: true },
    include_us_repo_balances: { type: "boolean", description: "Compare US funding forests with and without official repo balances." },
    use_available_markets: { type: "boolean", description: "Allow a result for complete markets if another source is unavailable." },
    day: { type: "string", description: "Optional trading date to inspect. Defaults to the latest scored date." },
  },
  additionalProperties: false,
  required: ["from", "through", "markets"],
};
export const fundingShockInputs = {
  type: "object",
  properties: {
    market: { type: "string", enum: Object.keys(names) },
    day: { type: "string", description: "A scored trading date in YYYY-MM-DD." },
    widening_bps: { type: "number", minimum: 0, maximum: 1000 },
    volume_drop_percent: { type: "number", minimum: 0, maximum: 100 },
    all_three: { type: "boolean", description: "Apply both changes to all three sessions instead of the final session only." },
  },
  additionalProperties: false,
  required: ["market", "day", "widening_bps", "volume_drop_percent"],
};
const reasons = {
  missing: "Required observations missing",
  contingency: "ECB contingency calculation",
  unordered_rates: "Rate percentiles out of order",
};

function exclusionLabel(market, reason) {
  return market === "united_kingdom" && reason === "contingency"
    ? "Bank of England fallback rate" : reasons[reason];
}

function item(tag, text, className) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  if (className) node.className = className;
  return node;
}

export function showMap(canvas, outlines, markets) {
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  if (!width || !height) return;
  const pixelRatio = Math.min(devicePixelRatio || 1, 2);
  canvas.width = Math.round(width * pixelRatio);
  canvas.height = Math.round(height * pixelRatio);
  const drawing = canvas.getContext("2d");
  if (!drawing) return;
  const project = (lon, lat) => [(lon + 180) / 360 * width, (82 - lat) / 145 * height];
  drawing.scale(pixelRatio, pixelRatio);
  drawing.fillStyle = "#e8eeeb";
  drawing.fillRect(0, 0, width, height);
  drawing.strokeStyle = "#a3b6b0";
  drawing.lineWidth = .65;
  for (const outline of outlines) {
    drawing.beginPath();
    for (let index = 0; index < outline.length; index++) {
      const point = project(...outline[index]);
      if (index === 0) drawing.moveTo(...point);
      else drawing.lineTo(...point);
    }
    drawing.stroke();
  }
  for (const { market, session } of markets) {
    const [x, y] = project(...anchors[market]);
    const color = !session ? "#536464" : session.alert ? "#963523" : "#175754";
    if (session?.alert) {
      drawing.fillStyle = "#96352325";
      drawing.beginPath();
      drawing.arc(x, y, 14, 0, 2 * Math.PI);
      drawing.fill();
    }
    drawing.lineWidth = 2;
    drawing.fillStyle = session ? color : "#e8eeeb";
    drawing.strokeStyle = color;
    drawing.beginPath();
    drawing.arc(x, y, 5.5, 0, 2 * Math.PI);
    drawing.fill();
    drawing.stroke();
    drawing.fillStyle = "#182733";
    drawing.font = "600 12px system-ui";
    drawing.textAlign = "center";
    drawing.fillText(names[market], x, market === "united_kingdom" ? y - 15 : y + 28);
  }
}

function marketCard({ market, session, exclusion, result }, day, explain) {
  const card = item("article", undefined, "liquidity-market");
  const header = item("header");
  const label = !session ? "No score" : session.alert ? "Unusual" : "Within range";
  header.append(item("h3", names[market]), item("strong", label, session?.alert ? "is-stress" : ""));
  card.append(header);
  if (!session) {
    const hasHistory = result.sessions[0] && day >= result.sessions[0].day;
    card.append(item("p", exclusion ? exclusionLabel(market, exclusion.reason) + "."
      : hasHistory ? "No complete trading session was collected for this date."
        : "Earlier complete sessions are needed before this market can be scored.", "quiet"));
    return card;
  }
  if (session.quarter_end) card.append(item("p", "Near quarter-end. Reporting dates can affect funding activity.", "quiet"));
  const highlights = result.features.map((feature, index) => ({
    feature, value: session.values[index], deviation: session.deviations[index],
  })).sort((left, right) => Math.abs(right.deviation) - Math.abs(left.deviation));
  const facts = item("dl", undefined, "liquidity-signals");
  for (const { feature, value } of highlights.slice(0, 3)) {
    facts.append(item("dt", feature.label), item("dd", number.format(value) + " " + feature.unit));
  }
  card.append(facts);
  const details = item("details");
  details.append(item("summary", "All signals and alert level"), item("p",
    "Score " + number.format(session.score) + " · Alert above " + number.format(result.fits[session.fit].threshold)
    + ". A higher score means conditions were less similar to previous sessions in this market.", "quiet"));
  details.append(table("Funding signals", ["Signal", "Value", "Distance from earlier typical level"], highlights.map(
    ({ feature, value, deviation }) => [feature.label, number.format(value) + " " + feature.unit, number.format(deviation)],
  )));
  card.append(details);
  const closest = item("details");
  closest.append(item("summary", "Show closest earlier sessions"));
  const explanation = item("div");
  explanation.setAttribute("aria-live", "polite");
  closest.append(explanation);
  closest.addEventListener("toggle", async () => {
    if (!closest.open || explanation.childElementCount > 0) return;
    explanation.replaceChildren(item("p", "Rebuilding the score from the source data…", "quiet"));
    try {
      const proof = await explain(market, day);
      explanation.replaceChildren(
        item("p", "Matched " + proof.signal_count + " funding signals. An exact match has distance 0.", "quiet"),
        table("Closest earlier trading sessions", ["Date", "Distance"],
          proof.neighbors.map(({ day, distance }) => [day, distance.toFixed(4)])),
      );
    } catch (error) {
      explanation.textContent = error.message;
    }
  });
  card.append(closest);
  return card;
}

function patternCard({ market, pattern, result }) {
  const card = item("article", undefined, "liquidity-market");
  const header = item("header");
  const label = pattern?.alert ? "Unusual" : pattern ? "Within range" : "No score";
  header.append(item("h3", names[market]), item("strong", label, pattern?.alert ? "is-stress" : ""));
  card.append(header);
  if (!pattern) {
    card.append(item("p", "This check needs three complete sessions and enough earlier matching data.", "quiet"));
    return card;
  }
  card.append(item("p", "Sessions used · " + pattern.days.join(", ")));
  card.append(item("p", pattern.single_day_alert
    ? "The single-session comparison flagged this date."
    : "The single-session comparison placed this date within range.", "quiet"));
  const fit = result.patterns.fits[pattern.fit];
  const details = item("details");
  details.append(item("summary", "Scores and earlier fitting windows"),
    table("Scores on the same date", ["Method", "Score", "Alert above"], [
      ["Three sessions", pattern.score.toFixed(4), fit.alert_above.toFixed(4)],
      ["Single session", pattern.single_day_score.toFixed(4), fit.single_day_alert_above.toFixed(4)],
    ]),
    item("p", "Fitted on " + fit.training_patterns + " patterns from " + fit.training_from + " to " + fit.training_through
      + ". Set the alert level on " + fit.calibration_patterns + " patterns from " + fit.calibration_from + " to "
      + fit.calibration_through + ".", "quiet"));
  card.append(details);
  return card;
}

function isolationCard({ market, isolation, pattern, result }) {
  const card = item("article", undefined, "liquidity-market");
  const header = item("header");
  const label = isolation?.alert ? "Unusual" : isolation ? "Within range" : "No score";
  header.append(item("h3", names[market]), item("strong", label, isolation?.alert ? "is-stress" : ""));
  card.append(header);
  if (!isolation) {
    card.append(item("p", "The forest needs three complete sessions and enough earlier patterns.", "quiet"));
    return card;
  }
  const fit = result.patterns.fits[isolation.fit];
  const level = result.isolation.alert_levels[isolation.fit];
  card.append(item("p", "Sessions used · " + pattern.days.join(", ")));
  const readout = item("dl", undefined, "liquidity-signals");
  readout.append(item("dt", "Unusualness score"), item("dd", isolation.score.toFixed(4)),
    item("dt", "Alert above"), item("dd", level.toFixed(4)));
  card.append(readout);
  const signals = item("details");
  const effects = result.features.map(({ label }, index) => [label, -isolation.signal_effects[index]]);
  effects.sort((left, right) => Math.abs(right[1]) - Math.abs(left[1]));
  const changes = item("dl", undefined, "liquidity-signals");
  changes.setAttribute("aria-label", "Score changes by funding signal");
  for (const [label, effect] of effects) {
    changes.append(item("dt", label), item("dd", (effect > 0 ? "+" : "") + effect.toFixed(4)));
  }
  signals.append(item("summary", "Signals behind this score"),
    item("p", "For each row, the forest scores the pattern again with that signal held at its earlier typical level for all three sessions.", "quiet"),
    changes);
  card.append(signals);
  const method = item("details");
  const matching = item("dl", undefined, "liquidity-signals");
  matching.setAttribute("aria-label", "Matching results on the same date");
  matching.append(
    item("dt", "Three-session matching"), item("dd", pattern.alert ? "Unusual" : "Within range"),
    item("dt", "Single-session matching"), item("dd", pattern.single_day_alert ? "Unusual" : "Within range"),
  );
  method.append(item("summary", "How this score was checked"),
    item("p", result.isolation.trees + " trees, each trained on " + result.isolation.patterns_per_tree
      + " earlier patterns. The fitting period included " + fit.training_patterns
      + " complete patterns from " + fit.training_from + " to " + fit.training_through
      + ". The alert level comes from " + fit.calibration_patterns + " separate patterns through "
      + fit.calibration_through + ".", "quiet"),
    matching);
  card.append(method);
  return card;
}

function repoCard(comparison, score) {
  const card = item("article", undefined, "liquidity-market");
  const header = item("header");
  const alert = score?.with_repo_balances_alert;
  header.append(item("h3", names.us), item("strong", alert ? "Unusual" : score ? "Within range" : "No score", alert ? "is-stress" : ""));
  card.append(header);
  if (!score) {
    card.append(item("p", "This check needs three complete funding sessions, valid balances for each day, and enough earlier history.", "quiet"));
    return card;
  }
  const fit = comparison.fits[score.fit];
  card.append(item("p", "Both forests scored " + score.days.join(", ") + "."));
  const comparisonList = item("dl", undefined, "liquidity-signals");
  comparisonList.append(
    item("dt", "With repo balances"), item("dd", score.with_repo_balances_alert ? "Unusual" : "Within range"),
    item("dt", "Rates and trading only"), item("dd", score.rates_and_trades_alert ? "Unusual" : "Within range"),
  );
  const details = item("details");
  details.append(item("summary", "Compare scores and fitting dates"),
    table("Matched scores", ["Forest", "Score", "Alert above"], [
      ["With balances", score.with_repo_balances_score.toFixed(4), fit.with_repo_balances_alert_above.toFixed(4)],
      ["Rates and trading only", score.rates_and_trades_score.toFixed(4), fit.rates_and_trades_alert_above.toFixed(4)],
    ]),
    item("p", "Fitted on " + fit.training_windows + " shared windows from " + fit.training_from + " to " + fit.training_through
      + ". Set alert levels on " + fit.calibration_windows + " shared windows through " + fit.calibration_through + ".", "quiet"));
  const signals = item("details");
  const effects = item("dl", undefined, "liquidity-signals");
  effects.setAttribute("aria-label", "Score changes by funding signal");
  for (const [index, feature] of comparison.features.entries()) {
    const change = -score.signal_effects[index];
    effects.append(item("dt", feature.label), item("dd", (change > 0 ? "+" : "") + change.toFixed(4)));
  }
  signals.append(item("summary", "Signals behind this score"),
    item("p", "Hold one signal at its earlier typical level across all three days and recalculate the score.", "quiet"), effects);
  card.append(comparisonList, details, signals);
  return card;
}

async function loadBatch(run, request, signal) {
  const published = request.part.source === "sterling";
  const url = published ? new URL(sterlingCopy, document.baseURI).href : request.url;
  const payload = await providerBytes(url, {
    accept: published ? "application/json" : request.accept,
    limit: request.max_bytes,
    signal,
  });
  signal?.throwIfAborted();
  return run({ action: "collect_liquidity", part: request.part, payload, published }, [payload.buffer]);
}

async function loadRepoBatch(run, request, signal) {
  const url = new URL(request.source.url);
  url.search = new URLSearchParams(request.source.parameters);
  const payload = await providerBytes(url.href, { accept: "application/json", limit: request.max_bytes, signal });
  signal?.throwIfAborted();
  return run({ action: "collect_repo_balances", feed: request.feed, window: request.window, payload }, [payload.buffer]);
}

class FundingCollection {
  constructor(selection, includeRepo) {
    this.selection = selection;
    this.includeRepo = includeRepo;
    this.requests = [];
    this.repoRequests = [];
    this.batches = new Map();
    this.repoBatches = [];
    this.issues = [];
  }

  get complete() {
    return this.requests.length > 0 && this.checked === this.total;
  }

  get checked() {
    return this.batches.size + this.repoBatches.length;
  }

  get total() {
    return this.requests.length + this.repoRequests.length;
  }

  availableMarkets() {
    return this.selection.markets.filter((market) => {
      const requests = this.requests.filter((request) => request.market === market);
      return requests.length > 0 && requests.every((request) => this.batches.has(request));
    });
  }

  async check(run, today, signal, progress = () => {}) {
    if (this.selection.through >= today) throw Error("Choose a date through yesterday so providers have time to publish.");
    if (!this.requests.length) {
      const requests = await run({ action: "liquidity_plan", selection: this.selection });
      this.repoRequests = this.includeRepo ? await run({ action: "repo_funding_plan", selection: this.selection }) : [];
      this.requests = requests;
    }
    this.issues = [];
    const unavailable = new Set();
    for (const request of this.requests) {
      signal?.throwIfAborted();
      if (this.batches.has(request) || unavailable.has(request.market)) continue;
      progress(this.checked, this.total, request.label);
      try {
        this.batches.set(request, await loadBatch(run, request, signal));
      } catch (error) {
        signal?.throwIfAborted();
        unavailable.add(request.market);
        this.issues.push(request.label + " · " + request.part.from + " to " + request.part.through + ". " + error.message);
      }
    }
    if (unavailable.has("us")) return;
    for (const request of this.repoRequests.slice(this.repoBatches.length)) {
      signal?.throwIfAborted();
      progress(this.checked, this.total, request.label);
      try {
        this.repoBatches.push(await loadRepoBatch(run, request, signal));
      } catch (error) {
        signal?.throwIfAborted();
        this.issues.push(request.label + " · " + request.window.from + " to " + request.window.through + ". " + error.message);
        break;
      }
    }
  }

  input(useAvailable) {
    const complete = this.complete;
    if (!complete && !useAvailable) throw Error("Some funding requests are unavailable. " + this.issues.join(" "));
    const markets = complete ? this.selection.markets : this.availableMarkets();
    if (!markets.length) throw Error("No selected market has complete funding inputs. " + this.issues.join(" "));
    return {
      selection: { ...this.selection, markets },
      batches: this.requests.filter(({ market }) => markets.includes(market)).map((request) => this.batches.get(request)),
      repo_balances: this.repoBatches.length === 2 && markets.includes("us") ? this.repoBatches : undefined,
      requested_coverage: complete ? undefined : {
        markets: this.selection.markets, include_us_repo_balances: this.includeRepo,
      },
    };
  }
}

export function liquidityWorkbench({ run, download, currentWorkspace }) {
  const form = get("form");
  const us = form.querySelector('input[name="market"][value="us"]');
  const includeRepo = get("repo-balances");
  us.addEventListener("change", () => { includeRepo.disabled = !us.checked; });
  document.getElementById("sources-open-sterling").addEventListener("click", () => {
    for (const input of form.querySelectorAll("input[name=market]")) {
      input.checked = input.value === "united_kingdom";
    }
    includeRepo.disabled = true;
    showRecovery();
    location.hash = "liquidity";
  });
  const submit = form.querySelector("button.primary");
  const indicator = get("progress");
  const output = get("result");
  const readout = get("status");
  const calendar = get("day");
  const canvas = get("map");
  const view = get("view");
  const buildLabel = submit.textContent.trim();
  const trainAvailable = get("train-available");
  const fundingControls = [...form.querySelectorAll('input[name="market"], input[type="date"], #liquidity-repo-balances')];
  const shockForm = get("shock-form");
  const shockMarket = get("shock-market");
  const shockStatus = get("shock-status");
  const today = new Date().toISOString().slice(0, 10);
  const yesterday = new Date(Date.now() - 86_400_000).toISOString().slice(0, 10);
  get("from").max = yesterday;
  const through = get("through");
  through.max = yesterday;
  through.min = get("from").min;
  through.value = yesterday;
  let report;
  let repoComparison;
  let repoDates = [];
  let dates = [];
  let rows = [];
  let outlines;
  let running;
  let resume;
  let revision = 0;
  let shockRevision = 0;
  let shockResult;

  const mapDates = () => view.value === "repo" ? repoDates : dates;

  async function testFundingShock({ market, day, widening_bps, volume_drop_percent, all_three }) {
    const workspace = currentWorkspace();
    const current = report ?? (await readWorkspace(workspace)).liquidity_report;
    if (!current || workspace !== currentWorkspace()) throw Error("Open a funding report in this workspace first.");
    const result = await run({
      action: "test_funding_shock",
      input: current.input,
      settings: { market, day, widening_bps, volume_drop_percent, duration: all_three ? "all_three" : "last_session" },
    });
    if (workspace !== currentWorkspace() || result.input_sha256 !== current.input_sha256) {
      throw Error("The workspace or the saved input checksum changed.");
    }
    return result;
  }

  function status(message, error = false) {
    readout.classList.toggle("error", error);
    readout.textContent = message;
  }

  function settings() {
    const workspace = currentWorkspace();
    const selection = {
      from: get("from").value, through: through.value, markets: new FormData(form).getAll("market"),
    };
    const includeRepoBalances = us.checked && includeRepo.checked;
    return { workspace, selection, includeRepoBalances, key: JSON.stringify([workspace, selection, includeRepoBalances]) };
  }

  function showRecovery() {
    const collection = !running && resume?.key === settings().key ? resume.collection : undefined;
    const hasIssues = Boolean(collection?.issues.length);
    const ready = hasIssues ? collection.availableMarkets() : [];
    get("recovery").hidden = !hasIssues;
    trainAvailable.hidden = !ready.length;
    submit.textContent = running ? "Working…" : hasIssues ? "Retry missing data" : buildLabel;
    const readyLabel = get("ready-markets");
    readyLabel.hidden = !ready.length;
    readyLabel.textContent = ready.length ? "Ready to train · " + ready.map((market) => names[market]).join(", ") : "";
    get("source-issues").replaceChildren(...(collection?.issues ?? []).map((issue) => item("li", issue)));
  }

  function enableSettings(enabled) {
    for (const control of fundingControls) control.disabled = !enabled || (control === includeRepo && !us.checked);
    submit.disabled = !enabled;
    get("file").disabled = !enabled;
    showRecovery();
  }

  function draw() {
    const mappedShock = view.value === "isolation" && get("shock-map").checked ? shockResult : undefined;
    const note = get("shock-map-note");
    note.hidden = !mappedShock;
    note.textContent = mappedShock ? "Map shows the combined test for " + names[mappedShock.settings.market] + "." : "";
    if (!outlines) return;
    if (view.value === "repo") {
      const score = repoComparison?.scores.find(({ days }) => days.at(-1) === calendar.value);
      showMap(canvas, outlines, [{ market: "us", session: score && { alert: score.with_repo_balances_alert } }]);
      return;
    }
    showMap(canvas, outlines, rows.map(({ market, session, pattern, isolation }) =>
      ({ market, session: mappedShock?.settings.market === market
        ? mappedShock.combined : { daily: session, pattern, isolation }[view.value] })));
  }

  function resetShock() {
    shockRevision++;
    shockResult = undefined;
    get("shock-map").checked = false;
    get("shock-result").hidden = true;
    get("shock-map-note").hidden = true;
    shockStatus.textContent = "";
    shockStatus.classList.remove("error");
  }

  function setDay(value) {
    calendar.value = value;
    if (!report) return;
    resetShock();
    const available = view.value === "isolation"
      ? report.markets.filter(({ isolation }) => isolation?.scores.some(({ day }) => day === value))
      : [];
    get("shock").hidden = available.length === 0;
    const selected = shockMarket.value;
    shockMarket.replaceChildren(...available.map(({ market }) => new Option(names[market], market)));
    if (available.some(({ market }) => market === selected)) shockMarket.value = selected;
    get("previous").disabled = !mapDates().some((date) => date < value);
    get("next").disabled = !mapDates().some((date) => date > value);
    get("calendar").textContent = value ? "Trading date " + value + ". Map locations represent whole markets."
      : "Choose a trading date.";
    const modelNote = get("model-note");
    modelNote.hidden = !["isolation", "repo"].includes(view.value);
    modelNote.textContent = view.value === "repo"
      ? "US research comparison. Both forests train and score on the same dates. Map scores describe conditions after the data are released."
      : "Research comparison · Each forest learns from earlier funding patterns. Another earlier period sets its alert level before it scores later sessions.";
    if (view.value === "repo") {
      const score = repoComparison.scores.find(({ days }) => days.at(-1) === value);
      get("day-results").replaceChildren(repoCard(repoComparison, score));
      draw();
      return;
    }
    rows = report.markets.map((result) => ({
      market: result.market, result, session: result.sessions.find(({ day }) => day === value),
      exclusion: result.excluded.find(({ day }) => day === value),
      pattern: result.patterns?.scores.find(({ days }) => days.at(-1) === value),
      isolation: result.isolation?.scores.find(({ day }) => day === value),
    }));
    const input = report.input;
    const explain = (market, day) => run({ action: "explain_liquidity", input, market, day });
    get("day-results").replaceChildren(...rows.map((row) =>
      view.value === "isolation" ? isolationCard(row)
        : view.value === "pattern" ? patternCard(row) : marketCard(row, value, explain)));
    draw();
  }

  function render(next) {
    report = next;
    repoComparison = next.markets.find(({ repo_comparison }) => repo_comparison)?.repo_comparison;
    repoDates = repoComparison?.scores.map(({ days }) => days.at(-1)) ?? [];
    output.hidden = false;
    const hasForestReview = next.markets.some(({ isolation }) => isolation);
    const availableViews = {
      daily: !hasForestReview || next.markets.some(({ sessions }) => sessions.length),
      pattern: next.markets.some(({ patterns }) => patterns?.scores.length),
      isolation: hasForestReview,
      repo: Boolean(repoComparison),
    };
    for (const option of view.options) {
      option.hidden = !availableViews[option.value];
      option.disabled = option.hidden;
    }
    get("view-picker").hidden = Object.values(availableViews).filter(Boolean).length < 2;
    view.value = repoComparison ? "repo" : hasForestReview ? "isolation" : "daily";
    const { from, through, markets } = next.input.selection;
    get("from").value = from;
    get("through").value = through;
    const requested = next.input.requested_coverage;
    for (const option of form.querySelectorAll("input[name=market]")) {
      option.checked = (requested?.markets ?? markets).includes(option.value);
    }
    includeRepo.checked = requested?.include_us_repo_balances ?? Boolean(repoComparison);
    includeRepo.disabled = Boolean(running) || !us.checked;
    const scope = get("scope");
    scope.hidden = !requested;
    scope.textContent = requested ? "Used in this report · " + markets.map((market) => names[market]).join(", ")
      + ". Requested markets · " + requested.markets.map((market) => names[market]).join(", ") + "."
      + (requested.include_us_repo_balances && !repoComparison ? " The requested US repo balance comparison was unavailable." : "") : "";
    const fields = next.markets.reduce((total, market) => total + market.source_fields, 0)
      + (repoComparison?.sources.reduce((total, source) => total + source.positions, 0) ?? 0);
    get("digest").textContent = number.format(fields) + " checked source fields in "
      + (next.input.batches.length + (repoComparison?.sources.length ?? 0)) + " batches · " + from + " to " + through;
    get("training-summary").replaceChildren(...next.markets.map(({ market, features, isolation, sessions }) => {
      const detail = isolation
        ? " over three sessions · " + number.format(isolation.alert_levels.length) + " fits with "
          + isolation.trees + " trees each · " + number.format(isolation.scores.length) + " later sessions scored"
        : " · " + number.format(sessions.length) + " later sessions scored by single-session matching";
      const row = item("li");
      row.append(item("strong", names[market]), " · " + features.length + " signals" + detail);
      if (isolation && !isolation.scores.length) {
        row.append(item("div", "No forest scores. Start earlier or check for missing funding signals in the data coverage below.", "quiet"));
      }
      return row;
    }));
    if (repoComparison) {
      const row = item("li");
      row.append(item("strong", "US with repo balances"), " · " + repoComparison.features.length + " signals · "
        + number.format(repoComparison.fits.length) + " forest fits · "
        + number.format(repoComparison.scores.length) + " later sessions compared");
      get("training-summary").append(row);
    }
    dates = [...new Set(next.markets.flatMap(({ sessions, excluded }) => [...sessions, ...excluded].map(({ day }) => day)))].sort();
    calendar.min = next.input.selection.from;
    calendar.max = next.input.selection.through;
    const lastScores = next.markets.map(({ sessions, isolation }) => (
      view.value === "isolation" ? isolation?.scores : sessions
    )?.at(-1)?.day).filter(Boolean);
    setDay((view.value === "repo" ? repoDates.at(-1) : lastScores.sort().at(-1)) ?? dates.at(-1) ?? calendar.max);
    const current = next;
    void landOutlines().then((result) => {
      if (report !== current) return;
      outlines = result;
      draw();
    }).catch(() => { if (report === current) get("calendar").textContent += " Map outlines could not load."; });
    showEpisodes();

    const sterling = markets.includes("united_kingdom");
    get("sterling-note").hidden = !sterling;
    const proof = get("proof");
    const quality = next.markets.map((market) => [
      names[market.market], number.format(market.source_fields), number.format(market.withheld_fields),
      number.format(market.observations_before_first_score), number.format(market.excluded.length),
    ]);
    const fitRows = next.markets.flatMap((market) => market.fits.map((fit) => [
      names[market.market], fit.training_from + " to " + fit.training_through,
      fit.calibration_from + " to " + fit.calibration_through,
      fit.first_score + " to " + fit.last_score, number.format(fit.threshold),
    ]));
    const forestFits = next.markets.flatMap(({ market, patterns, isolation }) => {
      if (!isolation) return [];
      const scoredByFit = new Map();
      for (const { day, fit } of isolation.scores) {
        const dates = scoredByFit.get(fit);
        if (dates) dates.push(day);
        else scoredByFit.set(fit, [day]);
      }
      return isolation.alert_levels.map((level, index) => {
        const fit = patterns.fits[index];
        const days = scoredByFit.get(index);
        return [names[market], fit.training_patterns + " · " + fit.training_from + " to " + fit.training_through,
          fit.calibration_patterns + " · " + fit.calibration_from + " to " + fit.calibration_through,
          days ? days.length + " · " + days[0] + " to " + days.at(-1) : "None", level.toFixed(4)];
      });
    });
    const missing = next.markets.flatMap((market) => market.excluded.map(({ day, reason, missing }) =>
      [names[market.market], day, exclusionLabel(market.market, reason), missing.map((signal) => signal.replaceAll("_", " ")).join(", ") || "—"]));
    const checks = next.episodes.map((episode) =>
      [episode.name, names[episode.market], episode.sessions, episode.alerts, episode.spread_only_alerts]);
    const patternCoverage = next.markets.filter(({ patterns }) => patterns).map(({ market, sessions, patterns, isolation }) => [
      names[market], sessions.length, patterns.scores.length,
      isolation?.scores.filter(({ alert }) => alert).length ?? "—",
      patterns.scores.filter(({ alert }) => alert).length,
      patterns.scores.filter(({ single_day_alert }) => single_day_alert).length,
    ]);
    const receipts = next.input.batches.map(({ part, raw_sha256, observations, retrieved_at, published_copy }) =>
      [sources[part.source], part.from + " to " + part.through, observations.length, published_copy?.retrieved_at ?? retrieved_at, retrieved_at, raw_sha256]);
    const checksums = item("p", "Model " + next.recipe + " · Input SHA-256 " + next.input_sha256, "quiet liquidity-hash");
    const repoEvidence = repoComparison ? [
      item("p", number.format(repoComparison.matched_sessions) + " eligible US sessions had both balances. "
        + number.format(repoComparison.sessions_missing_balances) + " lacked a valid current or prior balance.", "quiet"),
      table("OFR source receipts", ["Series", "Positions", "Unavailable", "Zero balance", "Received (UTC)", "Response SHA-256"],
        repoComparison.sources.map((source) => [source.series_key, source.positions, source.unavailable,
          source.zero, source.retrieved_at, source.response_sha256])),
    ] : [];
    proof.replaceChildren(checksums, ...repoEvidence,
      table("Data coverage", ["Market", "Source fields", "Unavailable fields", "Complete sessions before scoring", "Excluded dates"], quality),
      ...(patternCoverage.length ? [table("Three-session comparison", ["Market", "Daily report scored",
        "Matched dates", "Isolation forest flags", "Three-session matching flags", "Single-session matching flags"], patternCoverage)] : []),
      table("Historical checks against a one-spread rule", ["Window", "Market", "Sessions", "Model alerts", "Rule alerts"], checks),
      ...(forestFits.length ? [table("Isolation forest fitting periods",
        ["Market", "Training patterns", "Patterns for setting alert level", "Later sessions scored", "Alert above"], forestFits)] : []),
      table("Single-session fitting periods", ["Market", "Training", "Setting alert level", "Later sessions", "Alert above"], fitRows),
      table("Unscored dates with partial or special data", ["Market", "Date", "Reason", "Missing fields"], missing),
      table("Provider receipts", ["Source", "Period", "Fields", "Source checked (UTC)", "Received here (UTC)", "Response SHA-256"], receipts));
  }

  function showEpisodes() {
    if (!report) return;
    if (view.value === "repo") {
      get("episodes").replaceChildren(...repoComparison.review_windows.map((window) => {
        const entry = item("article", undefined, "liquidity-episode");
        const info = item("div");
        info.append(item("h3", window.name),
          item("p", number.format(window.compared) + " shared dates · " + window.with_repo_balances_flags
            + " flags with balances · " + window.rates_and_trades_flags + " flags using rates and trading only", "quiet"));
        const date = window.first_with_repo_balances_flag ?? window.first_rates_and_trades_flag
          ?? repoDates.find((day) => window.from <= day && day <= window.through);
        const button = item("button", date ? "Open " + date : "No sessions scored");
        button.type = "button";
        button.disabled = !date;
        button.addEventListener("click", () => {
          setDay(date);
          calendar.focus();
        });
        entry.append(info, button);
        return entry;
      }));
      return;
    }
    get("episodes").replaceChildren(...report.episodes.map((episode) => {
      const entry = item("article", undefined, "liquidity-episode");
      const header = item("div");
      header.append(item("h3", episode.name), item("p", names[episode.market] + " · " + episode.from + " to " + episode.through, "quiet"));
      const result = report.markets.find(({ market }) => market === episode.market);
      const inEpisode = (day) => day >= episode.from && day <= episode.through;
      const patterns = view.value === "daily" ? []
        : (result.patterns?.scores ?? []).filter(({ days }) => inEpisode(days.at(-1)));
      const rows = view.value === "isolation"
        ? (result.isolation?.scores ?? []).filter(({ day }) => inEpisode(day))
        : view.value === "pattern"
          ? patterns.map((score) => ({ ...score, day: score.days.at(-1) }))
          : result.sessions.filter(({ day }) => inEpisode(day));
      const scored = rows.length;
      const alerts = rows.filter(({ alert }) => alert).length;
      if (patterns.length) {
        const single = patterns.filter(({ single_day_alert }) => single_day_alert).length;
        const three = view.value === "isolation"
          ? patterns.filter(({ alert }) => alert).length + " three-session matching flags · " : "";
        header.append(item("p", "Same dates · " + three + single + " single-session matching flags", "quiet"));
      }
      const button = item("button", scored ? alerts + " of " + scored + " sessions flagged" : "No sessions scored");
      button.type = "button";
      button.disabled = !scored;
      button.addEventListener("click", () => {
        const date = (rows.find(({ alert }) => alert) ?? rows[0]).day;
        setDay(date);
        calendar.focus();
      });
      entry.append(header, button);
      if (episode.source) {
        const reference = item("a", "Published review");
        reference.href = episode.source;
        header.append(reference);
      }
      return entry;
    }));
  }

  async function train(useAvailable) {
    if (running) return;
    const { workspace, selection, includeRepoBalances, key } = settings();
    if (useAvailable && resume?.key !== key) return;
    if (resume?.key !== key) resume = { key, collection: new FundingCollection(selection, includeRepoBalances) };
    const { collection } = resume;
    const operation = new AbortController();
    running = operation;
    revision++;
    enableSettings(false);
    get("stop").hidden = useAvailable;
    indicator.hidden = false;
    indicator.removeAttribute("value");
    try {
      if (!useAvailable) {
        status("Preparing funding sources…");
        await collection.check(run, today, operation.signal, (checked, total, label) => {
          indicator.max = total;
          indicator.value = checked;
          status("Checked " + checked + " of " + total + " batches. Collecting " + label + ".");
        });
        operation.signal.throwIfAborted();
        if (!collection.complete) {
          status("Checked " + collection.checked + " of " + collection.total + " batches. Some sources need another check.");
          return;
        }
      }
      get("stop").hidden = true;
      indicator.removeAttribute("value");
      status("Training on earlier sessions and scoring later dates…");
      const result = await run({ action: "fit_liquidity", input: collection.input(useAvailable) });
      operation.signal.throwIfAborted();
      if (currentWorkspace() !== workspace) return;
      render(result);
      if (collection.complete) resume = undefined;
      const scored = result.markets.some(({ isolation }) => isolation?.scores.length);
      const message = !scored ? "No forest scores. Start earlier or review missing funding signals."
        : useAvailable ? "Funding stress map for the available markets is ready." : "Funding stress map is ready.";
      try {
        await updateWorkspace(workspace, (_state, record) => { record.liquidity_report = result; });
        if (currentWorkspace() === workspace) status(message + " Saved in this browser workspace.");
      } catch (error) {
        if (currentWorkspace() === workspace) status(message + " " + error.message + " Export the result to keep a copy.", true);
      }
    } catch (error) {
      if (currentWorkspace() === workspace) {
        status(operation.signal.aborted ? "Collection stopped. Use the training button to resume." : error.message,
          !operation.signal.aborted);
      }
    } finally {
      if (running === operation) {
        running = undefined;
        enableSettings(true);
        indicator.hidden = true;
        get("stop").hidden = true;
      }
    }
  }

  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void train(false);
  });
  form.addEventListener("input", () => {
    if (resume && resume.key !== settings().key) status("");
    showRecovery();
  });
  trainAvailable.addEventListener("click", () => { void train(true); });

  get("file").addEventListener("change", async ({ target }) => {
    const file = target.files[0];
    target.value = "";
    if (!file || running) return;
    const workspace = currentWorkspace();
    const operation = new AbortController();
    running = operation;
    revision++;
    enableSettings(false);
    status("Verifying and replaying the funding report…");
    try {
      if (file.size > 32 * 1024 * 1024) throw new Error("Choose a funding report no larger than 32 MiB.");
      const saved = JSON.parse(await file.text());
      const checked = await run({ action: "replay_liquidity", report: saved });
      operation.signal.throwIfAborted();
      if (currentWorkspace() !== workspace) return;
      render(checked);
      status("Verified. The report reproduced on this device.");
      await updateWorkspace(workspace, (_state, record) => { record.liquidity_report = checked; });
    } catch (error) {
      if (!operation.signal.aborted && currentWorkspace() === workspace) status(error.message, true);
    } finally {
      if (running === operation) {
        running = undefined;
        enableSettings(true);
      }
    }
  });

  shockForm.addEventListener("input", () => {
    resetShock();
    draw();
  });
  shockForm.addEventListener("submit", async (event) => {
    event.preventDefault();
    resetShock();
    const attempt = shockRevision;
    const button = get("shock-run");
    button.disabled = true;
    draw();
    shockStatus.textContent = "Checking the fitted model…";
    try {
      const result = await testFundingShock({
        market: shockMarket.value, day: calendar.value,
        widening_bps: get("shock-rate").valueAsNumber,
        volume_drop_percent: get("shock-volume").valueAsNumber,
        all_three: get("shock-duration").value === "all_three",
      });
      if (attempt !== shockRevision) return;
      shockResult = result;
      get("shock-threshold").textContent = "Unusual above " + result.alert_above.toFixed(4) +
        ". The alert level was set using data through " + result.calibration_through + ".";
      get("shock-scores").replaceChildren(...[
        ["Observed", result.observed],
        ["Higher premium", result.rates_only],
        ["Lower volume", result.volume_only],
        ["Both changes", result.combined],
      ].flatMap(([label, reading]) => [
        item("dt", label),
        item("dd", reading.score.toFixed(4) + (reading.alert ? " · Unusual" : " · Within range"),
          reading.alert ? "is-stress" : undefined),
      ]));
      get("shock-result").hidden = false;
      get("shock-map").checked = true;
      shockStatus.textContent = "";
      draw();
    } catch (error) {
      if (attempt !== shockRevision) return;
      shockStatus.classList.add("error");
      shockStatus.textContent = error.message;
    } finally {
      button.disabled = false;
    }
  });
  get("shock-map").addEventListener("change", draw);
  get("shock-save").addEventListener("click", () => {
    if (shockResult) download("beacon-funding-shock.json", JSON.stringify(shockResult), "application/json");
  });

  get("stop").addEventListener("click", () => running?.abort());
  view.addEventListener("change", () => {
    setDay(view.value === "repo" && !repoDates.includes(calendar.value) ? repoDates.at(-1) ?? calendar.value : calendar.value);
    showEpisodes();
  });
  calendar.addEventListener("change", () => setDay(calendar.value));
  calendar.addEventListener("input", () => setDay(calendar.value));
  get("next").addEventListener("click", () => setDay(mapDates().find((date) => date > calendar.value)));
  get("previous").addEventListener("click", () => setDay(mapDates().findLast((date) => date < calendar.value)));
  get("save").addEventListener("click", () => {
    if (report) download("beacon-liquidity-stress.json", JSON.stringify(report), "application/json");
  });
  if (typeof ResizeObserver === "function") new ResizeObserver(draw).observe(canvas);

  async function open() {
    const workspace = currentWorkspace();
    if (running || report) return;
    const opening = ++revision;
    try {
      const { liquidity_report } = await readWorkspace(workspace);
      if (liquidity_report && currentWorkspace() === workspace && opening === revision) {
        status("Reopening the saved funding report…");
        const checked = await run({ action: "replay_liquidity", report: liquidity_report });
        if (currentWorkspace() === workspace && opening === revision) {
          render(checked);
          status("");
        }
      }
    } catch (error) {
      if (opening === revision && currentWorkspace() === workspace) status(error.message, true);
    }
  }

  async function fitFunding({ from, through, markets, day, include_us_repo_balances = false, use_available_markets = false }) {
    const collection = new FundingCollection({ from, through, markets }, include_us_repo_balances === true);
    await collection.check(run, today);
    const result = await run({ action: "fit_liquidity", input: collection.input(use_available_markets === true) });
    return {
      recipe: result.recipe,
      input_checksum: result.input_sha256,
      selection: result.input.selection,
      requested_coverage: result.input.requested_coverage,
      source_issues: collection.issues.length ? collection.issues : undefined,
      receipts: result.input.batches.map(({ part, retrieved_at, raw_sha256, published_copy }) =>
        ({ part, retrieved_at, raw_sha256, published_copy })),
      markets: result.markets.map((market) => {
        const date = day ?? market.sessions.at(-1)?.day ?? null;
        const session = market.sessions.find((row) => row.day === date);
        return {
          market: market.market, date, scored_sessions: market.sessions.length,
          source_fields: market.source_fields, funding_signals: market.features.length,
          forest_fit_windows: market.isolation?.alert_levels.length ?? 0,
          matched_later_sessions: market.isolation?.scores.length ?? 0,
          unavailable_fields: market.withheld_fields, excluded_dates: market.excluded.length,
          daily: session ? { score: session.score, alert: session.alert,
            signals: market.features.map((feature, i) =>
              ({ label: feature.label, unit: feature.unit, value: session.values[i] })) } : null,
          isolation: market.isolation?.scores.find((row) => row.day === date) ?? null,
          repo_comparison: market.repo_comparison && {
            recipe: market.repo_comparison.recipe,
            sources: market.repo_comparison.sources,
            funding_signals: market.repo_comparison.features.length,
            fit_windows: market.repo_comparison.fits.length,
            review_windows: market.repo_comparison.review_windows,
            selected: market.repo_comparison.scores.find(({ days }) => days.at(-1) === date) ?? null,
          },
        };
      }),
    };
  }

  return {
    open,
    fitFunding,
    testFundingShock,
    clear() {
      resetShock();
      revision++;
      running?.abort();
      resume = undefined;
      report = undefined;
      repoComparison = undefined;
      repoDates = [];
      dates = [];
      rows = [];
      view.value = "daily";
      output.hidden = true;
      status("");
      running = undefined;
      enableSettings(true);
      indicator.hidden = true;
      get("stop").hidden = true;
      if (["#training", "#liquidity"].includes(location.hash)) void open();
    },
  };
}

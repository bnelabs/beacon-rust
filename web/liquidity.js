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
    day: { type: "string", description: "Optional trading date to inspect. Defaults to the latest scored date." },
  },
  additionalProperties: false,
  required: ["from", "through", "markets"],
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
      + " earlier patterns. Fitted on data from " + fit.training_from + " to " + fit.training_through
      + ". The alert level comes from " + fit.calibration_patterns + " separate patterns through "
      + fit.calibration_through + ".", "quiet"),
    matching);
  card.append(method);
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

export function liquidityWorkbench({ run, download, currentWorkspace }) {
  const form = get("form");
  document.getElementById("sources-open-sterling").addEventListener("click", () => {
    for (const input of form.querySelectorAll("input[name=market]")) {
      input.checked = input.value === "united_kingdom";
    }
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
  const today = new Date().toISOString().slice(0, 10);
  const yesterday = new Date(Date.now() - 86_400_000).toISOString().slice(0, 10);
  get("from").max = yesterday;
  const through = get("through");
  through.max = yesterday;
  through.min = get("from").min;
  through.value = yesterday;
  let report;
  let dates = [];
  let rows = [];
  let outlines;
  let running;
  let resume;
  let revision = 0;

  function status(message, error = false) {
    readout.classList.toggle("error", error);
    readout.textContent = message;
  }

  function draw() {
    if (outlines) showMap(canvas, outlines, rows.map(({ market, session, pattern, isolation }) =>
      ({ market, session: { daily: session, pattern, isolation }[view.value] })));
  }

  function setDay(value) {
    calendar.value = value;
    if (!report) return;
    get("previous").disabled = !dates.some((date) => date < value);
    get("next").disabled = !dates.some((date) => date > value);
    get("calendar").textContent = value ? "Trading date " + value + ". Map locations represent whole markets."
      : "Choose a trading date.";
    rows = report.markets.map((result) => ({
      market: result.market, result, session: result.sessions.find(({ day }) => day === value),
      exclusion: result.excluded.find(({ day }) => day === value),
      pattern: result.patterns?.scores.find(({ days }) => days.at(-1) === value),
      isolation: result.isolation?.scores.find(({ day }) => day === value),
    }));
    const input = report.input;
    const explain = (market, day) => run({ action: "explain_liquidity", input, market, day });
    get("model-note").hidden = view.value !== "isolation";
    get("day-results").replaceChildren(...rows.map((row) =>
      view.value === "isolation" ? isolationCard(row)
        : view.value === "pattern" ? patternCard(row) : marketCard(row, value, explain)));
    draw();
  }

  function render(next) {
    report = next;
    output.hidden = false;
    const canShowPatterns = next.markets.some(({ patterns }) => patterns?.scores.length);
    get("view-picker").hidden = !canShowPatterns;
    const canShowIsolation = next.markets.some(({ isolation }) => isolation?.scores.length);
    view.querySelector('[value="isolation"]').disabled = !canShowIsolation;
    view.querySelector('[value="isolation"]').hidden = !canShowIsolation;
    view.value = canShowIsolation ? "isolation" : "daily";
    const { from, through, markets } = next.input.selection;
    get("from").value = from;
    get("through").value = through;
    for (const option of form.querySelectorAll("input[name=market]")) {
      option.checked = markets.includes(option.value);
    }
    const fields = next.markets.reduce((total, market) => total + market.source_fields, 0);
    get("digest").textContent = number.format(fields) + " checked source fields in "
      + next.input.batches.length + " batches · " + from + " to " + through;
    get("training-summary").replaceChildren(...next.markets.map(({ market, features, isolation, sessions }) => {
      const detail = isolation?.scores.length
        ? number.format(isolation.alert_levels.length) + " forest fits · " + number.format(isolation.scores.length) + " later sessions compared"
        : number.format(sessions.length) + " later sessions scored by single-session matching";
      const row = item("li");
      row.append(item("strong", names[market]), " · " + features.length + " signals · " + detail);
      return row;
    }));
    dates = [...new Set(next.markets.flatMap(({ sessions, excluded }) => [...sessions, ...excluded].map(({ day }) => day)))].sort();
    calendar.min = next.input.selection.from;
    calendar.max = next.input.selection.through;
    const lastScores = next.markets.map(({ sessions, isolation }) => (
      view.value === "isolation" ? isolation?.scores : sessions
    )?.at(-1)?.day).filter(Boolean);
    setDay(lastScores.sort().at(-1) ?? dates.at(-1) ?? calendar.max);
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
    proof.replaceChildren(checksums,
      table("Data coverage", ["Market", "Source fields", "Unavailable fields", "Complete sessions before scoring", "Excluded dates"], quality),
      ...(patternCoverage.length ? [table("Three-session comparison", ["Market", "Daily report scored",
        "Matched dates", "Isolation forest flags", "Three-session matching flags", "Single-session matching flags"], patternCoverage)] : []),
      table("Historical checks against a one-spread rule", ["Window", "Market", "Sessions", "Model alerts", "Rule alerts"], checks),
      table("Earlier fitting periods", ["Market", "Training", "Setting alert level", "Later sessions", "Alert above"], fitRows),
      table("Unscored dates with partial or special data", ["Market", "Date", "Reason", "Missing fields"], missing),
      table("Provider receipts", ["Source", "Period", "Fields", "Source checked (UTC)", "Received here (UTC)", "Response SHA-256"], receipts));
  }

  function showEpisodes() {
    if (!report) return;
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

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (running) return;
    const workspace = currentWorkspace();
    const selection = {
      from: get("from").value, through: through.value, markets: new FormData(form).getAll("market"),
    };
    const key = JSON.stringify([workspace, selection]);
    if (resume?.key !== key) resume = { key, collected: [] };
    const collected = resume.collected;
    const operation = new AbortController();
    running = operation;
    revision++;
    submit.disabled = true;
    get("file").disabled = true;
    submit.textContent = "Working…";
    get("stop").hidden = false;
    indicator.hidden = false;
    indicator.removeAttribute("value");
    status("Preparing funding sources…");
    try {
      if (selection.through >= today) throw new Error("Choose a date through yesterday so providers have time to publish.");
      const requests = await run({ action: "liquidity_plan", selection });
      indicator.max = requests.length;
      indicator.value = collected.length;
      for (const request of requests.slice(collected.length)) {
        operation.signal.throwIfAborted();
        status("Checked " + collected.length + " of " + requests.length + " batches. Collecting "
          + request.label + " (" + request.part.from.slice(0, 4) + ").");
        try {
          collected.push(await loadBatch(run, request, operation.signal));
        } catch (error) {
          operation.signal.throwIfAborted();
          throw new Error(request.label + " · " + request.part.from + " to " + request.part.through + ". " + error.message);
        }
        indicator.value = collected.length;
      }
      operation.signal.throwIfAborted();
      get("stop").hidden = true;
      indicator.removeAttribute("value");
      status("Training on earlier sessions and scoring later dates…");
      const result = await run({ action: "fit_liquidity", input: { selection, batches: collected } });
      operation.signal.throwIfAborted();
      if (currentWorkspace() !== workspace) return;
      render(result);
      resume = undefined;
      const noScores = result.markets.every(({ sessions }) => !sessions.length);
      const message = noScores ? "Collect a longer range to score later dates." : "Funding stress map is ready.";
      try {
        await updateWorkspace(workspace, (_state, record) => { record.liquidity_report = result; });
        if (currentWorkspace() === workspace) status(message + " Saved in this browser workspace.");
      } catch (error) {
        if (currentWorkspace() === workspace) status(message + " " + error.message + " Export the result to keep a copy.", true);
      }
    } catch (error) {
      if (currentWorkspace() === workspace) {
        status(operation.signal.aborted ? "Collection stopped. Choose " + buildLabel + " to resume."
          : error.message + (collected.length ? " Choose " + buildLabel + " to resume." : ""), !operation.signal.aborted);
      }
    } finally {
      if (running === operation) {
        running = undefined;
        submit.disabled = false;
        submit.textContent = buildLabel;
        get("file").disabled = false;
        indicator.hidden = true;
        get("stop").hidden = true;
      }
    }
  });

  get("file").addEventListener("change", async ({ target }) => {
    const file = target.files[0];
    target.value = "";
    if (!file || running) return;
    const workspace = currentWorkspace();
    const operation = new AbortController();
    running = operation;
    revision++;
    submit.disabled = true;
    target.disabled = true;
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
        target.disabled = false;
        running = undefined;
        submit.disabled = false;
      }
    }
  });

  get("stop").addEventListener("click", () => running?.abort());
  view.addEventListener("change", () => {
    setDay(calendar.value);
    showEpisodes();
  });
  calendar.addEventListener("change", () => setDay(calendar.value));
  calendar.addEventListener("input", () => setDay(calendar.value));
  get("next").addEventListener("click", () => setDay(dates.find((date) => date > calendar.value)));
  get("previous").addEventListener("click", () => setDay(dates.findLast((date) => date < calendar.value)));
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
        const checked = await run({ action: "replay_liquidity", report: liquidity_report });
        if (currentWorkspace() === workspace && opening === revision) render(checked);
      }
    } catch (error) {
      if (opening === revision && currentWorkspace() === workspace) status(error.message, true);
    }
  }

  async function fitFunding({ from, through, markets, day }) {
    const selection = { from, through, markets };
    if (through >= today) throw new Error("Choose a date through yesterday so providers have time to publish.");
    const requests = await run({ action: "liquidity_plan", selection });
    const batches = [];
    for (const request of requests) batches.push(await loadBatch(run, request));
    const result = await run({ action: "fit_liquidity", input: { selection, batches } });
    return {
      recipe: result.recipe,
      input_checksum: result.input_sha256,
      selection,
      receipts: batches.map(({ part, retrieved_at, raw_sha256, published_copy }) =>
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
        };
      }),
    };
  }

  return {
    open,
    fitFunding,
    clear() {
      revision++;
      running?.abort();
      resume = undefined;
      report = undefined;
      dates = [];
      rows = [];
      view.value = "daily";
      output.hidden = true;
      status("");
      if (running) {
        running = undefined;
        submit.disabled = false;
        submit.textContent = buildLabel;
        get("file").disabled = false;
        indicator.hidden = true;
        get("stop").hidden = true;
      }
      if (["#training", "#liquidity"].includes(location.hash)) void open();
    },
  };
}

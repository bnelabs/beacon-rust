import { readWorkspace, saveWorkspace, updateWorkspace } from "./workspace.js";

const element = (id) => document.getElementById(id);
const idFor = (history) => history.feed.replaceAll("_", "-");
const historyFor = (state, id) => state.monitoring.find((history) => idFor(history) === id);
const replaceHistory = (state, id, history) => {
  state.monitoring = state.monitoring.filter((entry) => idFor(entry) !== id);
  state.monitoring.push(history);
};
const unitLabels = {
  percent: "%", usd_billions: "billion USD", percent_of_gdp: "% of GDP",
  percentage_points: "percentage points", index_1982_84: "index points",
};

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

export function monitoring({ run, currentWorkspace, perform, status }) {
  const select = element("feed-select");
  const refresh = element("feed-refresh");
  const interval = element("feed-interval");
  const direction = element("feed-direction");
  const amount = element("feed-amount");
  const cutoff = element("feed-cutoff");
  const call = (operation, args = {}) => run({ action: "monitor", operation, ...args });
  let catalogue;
  let automatic = false;

  async function feeds() {
    if (!catalogue) catalogue = await call("list");
    return catalogue;
  }

  function show(view, showSettings) {
    const { contract, observations, latest_refresh: checked } = view;
    if (select.value !== contract.id) return;
    let latest;
    for (let index = observations.length - 1; index >= 0; index--) {
      if (observations[index].observation.value !== null) {
        latest = observations[index];
        break;
      }
    }
    const unit = unitLabels[contract.unit] ?? contract.unit;
    element("feed-result").hidden = false;
    element("feed-name").textContent = contract.title;
    element("feed-summary").textContent = latest
      ? latest.observation.value + " " + unit + " · " + latest.observation.period + " · " + view.freshness
      : "No certified value is available by this cutoff.";
    if (showSettings) {
      const hours = view.schedule?.every_hours;
      if (hours && !Array.from(interval.options).some((option) => option.value === String(hours))) {
        interval.add(new Option("Every " + hours + " hours", hours));
      }
      interval.value = hours ?? "";
      direction.value = view.threshold?.direction ?? "";
      amount.value = view.threshold?.amount ?? "";
    }
    const table = document.createElement("table");
    const header = table.createTHead().insertRow();
    for (const label of ["Date", "Value", "Revision"]) {
      const column = text("th", label);
      column.scope = "col";
      header.append(column);
    }
    const body = table.createTBody();
    for (const { observation } of observations.slice(-30).reverse()) {
      const row = body.insertRow();
      row.insertCell().textContent = observation.period;
      row.insertCell().textContent = observation.value ?? "Unavailable";
      row.insertCell().textContent = observation.revision;
    }
    element("feed-observations").replaceChildren(observations.length ? table : "");
    const alerts = (view.alerts ?? []).slice(-100).reverse().map((alert) => {
      const details = document.createElement("details");
      details.append(
        text("summary", alert.value + " " + unit + " · " + alert.period),
        text("p", "Recorded " + alert.raised_at + " · revision " + alert.revision),
        text("p", "Rule " + alert.rule.direction.replaceAll("_", " ") + " " + alert.rule.amount + " " + unit),
        text("code", alert.response_sha256),
      );
      return details;
    });
    element("feed-alerts").replaceChildren(...(alerts.length ? alerts : [text("p", "No recorded alerts by this cutoff.")]));
    const checks = [
      "Series " + contract.series_key,
      observations.length + " observations · " + observations.filter((row) => row.observation.value === null).length + " reported without a value",
      "Known by " + view.cutoff,
    ];
    if (checked) checks.push("Last check " + checked.finished_at + " · " + checked.detail);
    if (latest) checks.push("First seen " + latest.first_seen_at + " · provider publication " + (latest.observation.published_at ?? "unknown"));
    if (view.schedule) checks.push("Next check due " + view.schedule.due_at);
    const proof = checks.map((line) => text("p", line));
    if (view.input_digest) proof.push(text("code", view.input_digest));
    element("feed-proof").replaceChildren(...proof);
  }

  async function inspect(loadSettings = true) {
    const id = select.value;
    const workspace = currentWorkspace();
    const { state } = await readWorkspace(workspace);
    const item = (await feeds()).find(({ contract }) => contract.id === id);
    if (id !== select.value || workspace !== currentWorkspace() || !item) return;
    refresh.disabled = !item.direct;
    interval.disabled = !item.direct;
    element("feed-direct").textContent = item.direct
      ? "Automatic refresh runs while this page is open and active."
      : "This provider requires a separate connection. Saved records can be opened from a workspace backup.";
    element("feed-link").href = item.contract.source_url;
    const view = await call("inspect", { id, history: historyFor(state, id), cutoff: cutoff.value.trim() || null });
    if (workspace === currentWorkspace()) show(view, loadSettings);
  }

  async function refreshFeed(id, workspaceId, scheduled = false) {
    const workspace = await readWorkspace(workspaceId);
    const prepared = await call("prepare", { id, history: historyFor(workspace.state, id), scheduled });
    if (!prepared) return;
    if (scheduled) {
      replaceHistory(workspace.state, id, prepared.history);
      await saveWorkspace(workspace);
    }
    let payload = new Uint8Array();
    let failure = null;
    try {
      payload = await providerBytes(prepared.request);
    } catch (error) {
      failure = error.message;
    }
    const { started, window, ticket } = prepared;
    const view = await updateWorkspace(workspaceId, async (state) => {
      const history = historyFor(state, id) ?? prepared.history;
      const outcome = await run({ action: "finish_monitor", check: { history, started, window, ticket, failure }, payload });
      if (!outcome) return null;
      replaceHistory(state, id, outcome.history);
      return outcome.view;
    });
    if (view && currentWorkspace() === workspaceId && id === select.value) {
      // Keep the cutoff chosen in the inspection field.
      await inspect(false);
    }
    return view?.latest_refresh?.detail;
  }

  async function tick() {
    if (document.hidden || automatic) return;
    automatic = true;
    try {
      const workspaceId = currentWorkspace();
      const { state } = await readWorkspace(workspaceId);
      const overdue = state.monitoring.filter((row) => row.schedule && Date.parse(row.schedule.due_at) <= Date.now());
      if (!overdue.length) return;
      const available = new Set((await feeds()).filter((feed) => feed.direct).map((feed) => feed.contract.id));
      const due = overdue.find((row) => available.has(idFor(row)));
      if (due) {
        await refreshFeed(idFor(due), workspaceId, true);
      }
    } catch (error) {
      if (location.hash === "#monitoring") status("feed-status", error.message, true);
    } finally {
      automatic = false;
    }
  }

  select.addEventListener("change", () => perform("feed-status", "Reading the selected series…", inspect));
  element("feed-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("feed-status", "Checking the saved records…", () => inspect(false), event.submitter);
  });
  refresh.addEventListener("click", () => perform("feed-status", "Requesting the official series…", () => refreshFeed(select.value, currentWorkspace()), refresh));
  element("rule-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("rule-status", "Saving the series rules…", async () => {
      if (direction.value && !Number.isFinite(amount.valueAsNumber)) throw new Error("Enter a number for the alert threshold.");
      const id = select.value;
      const workspaceId = currentWorkspace();
      const threshold = direction.value ? { direction: direction.value, amount: amount.valueAsNumber } : null;
      const hours = !interval.disabled && interval.value ? Number(interval.value) : null;
      await updateWorkspace(workspaceId, async (state) => {
        const updated = await call("configure", { id, history: historyFor(state, id), threshold, interval: hours });
        replaceHistory(state, id, updated.history);
        return updated.view;
      });
      if (currentWorkspace() === workspaceId) await inspect();
      void tick();
      return "Rules saved for this workspace.";
    }, event.submitter);
  });
  setInterval(tick, 30_000);
  document.addEventListener("visibilitychange", tick);

  return {
    open: () => perform("feed-status", "Reading saved series…", async () => {
      const items = await feeds();
      if (!select.options.length) select.replaceChildren(...items.map(({ contract }) =>
        new Option(contract.title + " · " + contract.provider, contract.id)));
      await inspect();
      void tick();
    }),
    clear: () => { element("feed-result").hidden = true; cutoff.value = ""; },
  };
}

async function providerBytes(plan) {
  const target = new URL(plan.url);
  target.search = new URLSearchParams(plan.parameters);
  const controller = new AbortController();
  const timeout = setTimeout(() => controller.abort(), 10_000);
  try {
    const response = await fetch(target, {
      headers: plan.accept ? { Accept: plan.accept } : {},
      credentials: "omit",
      redirect: "error",
      signal: controller.signal,
    });
    if (!response.ok) throw new Error("Provider returned HTTP " + response.status + ".");
    if (!response.body) throw new Error("The provider returned an empty response.");
    const reader = response.body.getReader();
    const parts = [];
    let length = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      length += value.length;
      if (length > 512 * 1024) {
        await reader.cancel();
        throw new Error("Provider response exceeds the size limit.");
      }
      parts.push(value);
    }
    const bytes = new Uint8Array(length);
    let offset = 0;
    for (const part of parts) { bytes.set(part, offset); offset += part.length; }
    return bytes;
  } catch (error) {
    if (error.name === "AbortError" || error.name === "TypeError") {
      throw new Error("The provider could not be reached. Saved records remain available.");
    }
    throw error;
  } finally {
    clearTimeout(timeout);
  }
}

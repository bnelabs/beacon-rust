import { providerBytes } from "./provider.js";
import { readWorkspace, saveWorkspace, updateWorkspace } from "./workspace.js";

const element = (id) => document.getElementById(id);
const replaceHistory = (state, history) => {
  state.monitoring = state.monitoring.filter((entry) => entry.feed !== history.feed);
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

  function historyFor(state, id) {
    const token = catalogue.find(({ contract }) => contract.id === id)?.feed;
    return state.monitoring.find((history) => history.feed === token);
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
    if (contract.id === "cftc-treasury-net-short")
      checks.push("Short minus long contracts held by leveraged funds. These dates show when the positions were measured.");
    if (contract.id === "imf-us-household-debt")
      checks.push("Annual US household debt across all instruments, as a share of GDP.");
    if (checked) checks.push("Last check " + checked.finished_at + " · " + checked.detail);
    if (latest) {
      checks.push("First seen " + latest.first_seen_at + " · provider publication " + (latest.observation.published_at ?? "unknown"));
      if (latest.response.hosted_retrieved_at) checks.push("The hosted copy was retrieved " + latest.response.hosted_retrieved_at);
      if (latest.response.metadata_sha256) checks.push("File metadata checksum " + latest.response.metadata_sha256);
    }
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
    const canRefresh = item.direct || item.snapshot;
    refresh.hidden = !canRefresh;
    refresh.disabled = !canRefresh;
    interval.disabled = !canRefresh;
    element("feed-files").hidden = canRefresh;
    element("feed-direct").textContent = item.snapshot
      ? "Checks the latest " + item.contract.provider + " copy verified for this site."
      : item.direct ? "Automatic refresh runs while this app is open and active."
        : "Import the files provided by FRED or open a backup from the Mac app.";
    element("feed-link").href = item.contract.source_url;
    element("feed-terms").href = item.contract.terms_url;
    element("feed-citation").textContent = item.contract.citation;
    const view = await call("inspect", { id, history: historyFor(state, id), cutoff: cutoff.value.trim() || null });
    if (workspace === currentWorkspace()) show(view, loadSettings);
  }

  async function refreshFeed(id, workspaceId, scheduled = false, localFiles) {
    const workspace = await readWorkspace(workspaceId);
    const prepared = await call("prepare", {
      id, history: historyFor(workspace.state, id), scheduled, file_window: localFiles?.window,
    });
    if (!prepared) return;
    if (scheduled) {
      replaceHistory(workspace.state, prepared.history);
      await saveWorkspace(workspace);
    }
    let payload = localFiles?.payload ?? new Uint8Array();
    let failure = null;
    if (!localFiles) {
      try {
        const plan = prepared.request;
        const target = new URL(plan.url, import.meta.url);
        target.search = new URLSearchParams(plan.parameters);
        payload = await providerBytes(target, { accept: plan.accept, limit: plan.snapshot ? 1024 * 1024 : undefined });
      } catch (error) {
        failure = error.message;
      }
    }
    const { started, window, ticket } = prepared;
    const view = await updateWorkspace(workspaceId, async (state) => {
      const history = historyFor(state, id) ?? prepared.history;
      const outcome = await run({
        action: "finish_monitor",
        check: { history, started, window, ticket, failure, file: Boolean(localFiles) },
        payload,
        metadata: localFiles?.metadata,
      });
      if (!outcome) return null;
      replaceHistory(state, outcome.history);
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
      const due = (await feeds()).find((item) => (item.direct || item.snapshot) && overdue.some(({ feed }) => feed === item.feed));
      if (due) await refreshFeed(due.contract.id, workspaceId, true);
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
  element("feed-file-form").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    void perform("feed-status", "Checking FRED's files…", async () => {
      const window = { from: element("feed-from").value, through: element("feed-through").value };
      const [payload, metadata] = await Promise.all(["feed-payload", "feed-metadata"].map(async (id) => {
        const file = element(id).files[0];
        if (!file || file.size > 512 * 1024) throw new Error("Choose a JSON file under 512 KiB for each FRED response.");
        return new Uint8Array(await file.arrayBuffer());
      }));
      return refreshFeed("fred-rrp", workspace, false, { window, payload, metadata });
    }, event.submitter);
  });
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
        replaceHistory(state, updated.history);
        return updated.view;
      });
      if (currentWorkspace() === workspaceId) await inspect();
      void tick();
      return "Rules saved for this workspace.";
    }, event.submitter);
  });
  const today = new Date();
  element("feed-through").value = today.toISOString().slice(0, 10);
  today.setUTCDate(today.getUTCDate() - 45);
  element("feed-from").value = today.toISOString().slice(0, 10);
  setInterval(tick, 30_000);
  document.addEventListener("visibilitychange", tick);

  return {
    open: (chosenId) => perform("feed-status", "Reading saved series…", async () => {
      const items = await feeds();
      if (!select.options.length) select.replaceChildren(...items.map(({ contract }) =>
        new Option(contract.title + " · " + contract.provider, contract.id)));
      if (chosenId && items.some(({ contract }) => contract.id === chosenId)) select.value = chosenId;
      await inspect();
      void tick();
    }),
    clear: () => { element("feed-result").hidden = true; cutoff.value = ""; },
  };
}

import { toolJson } from "./calculation-tools.js";
import { providerBytes } from "./provider.js";
import { table } from "./table.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (key) => document.getElementById("owned-" + key);
const limit = 2 * 1024 * 1024;
const fields = [
  "id", "title", "provider", "series_key", "endpoint", "source_page", "unit",
  "cadence", "format", "rows_path", "period_field", "value_field", "published_field",
];
const matches = ["select", "unit_check"];

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function settings() {
  const source = { schema_version: 1, fresh_days: Number(get("fresh_days").value) };
  for (const field of fields) source[field] = get(field).value.trim();
  if (source.format === "csv") source.rows_path = "";
  for (const match of matches) {
    source[match] = {
      field: get(match + "-field").value.trim(), value: get(match + "-value").value.trim(),
    };
  }
  return source;
}

function showSettings(source) {
  for (const field of [...fields, "fresh_days"]) get(field).value = source[field];
  for (const match of matches) {
    get(match + "-field").value = source[match].field;
    get(match + "-value").value = source[match].value;
  }
  get("path-field").hidden = source.format === "csv";
  get("fields").open = !source.id;
  get("secret").value = "";
  get("file").value = "";
  get("settings").hidden = false;
  get("access").hidden = false;
  get("title").focus();
}

function accessHeader() {
  const key = get("secret").value;
  get("secret").value = "";
  if (!key) return {};
  if (!/^[\x21-\x7e]{1,4096}$/.test(key)) throw new Error("Enter an access key without spaces.");
  return get("auth-kind").value === "bearer" ? { Authorization: "Bearer " + key } : { "X-API-Key": key };
}

const date = (at) => new Date(at).toISOString();
const unitLabel = (unit) => Array.from(get("unit").options)
  .find((option) => option.value === unit)?.textContent ?? unit;
const valueLabel = (row) => row.value === null ? "Unavailable" : String(row.value);
const freshText = {
  fresh: "Current within the chosen freshness limit",
  stale: "Older than the chosen freshness limit",
  unavailable: "No values were available at this cutoff",
};

export function customSources({ run, perform, download, currentWorkspace }) {
  let pending;
  let result;
  let working = false;

  async function work(message, operation, control) {
    if (working) return;
    working = true;
    try { await perform("owned-status", message, operation, control); }
    finally { working = false; }
  }

  async function sourceList(workspace, selected) {
    const { state } = await readWorkspace(workspace);
    if (workspace !== currentWorkspace()) return [];
    const histories = state.custom_sources ?? [];
    get("picker").replaceChildren(...histories.map(({ source }) => new Option(source.title, source.id)));
    if (histories.some(({ source }) => source.id === selected)) get("picker").value = selected;
    get("saved").hidden = !histories.length;
    get("access").hidden = !histories.length && get("settings").hidden;
    return histories;
  }

  function render(view) {
    result = view;
    const target = get("result-body");
    const label = unitLabel(view.source.unit);
    const count = view.observations.length;
    target.replaceChildren(text("h2", view.source.title),
      text("p", count + " saved dates · " + view.missing_values + " blank values"),
      text("p", freshText[view.freshness]));
    if (view.last_check) target.append(text("p", view.last_check.detail));
    if (count) {
      target.append(table("Most recent saved observations", ["Period", label, "Revision"],
        view.observations.slice(-12).reverse().map(({ observation: row }) =>
          [row.period, valueLabel(row), String(row.revision)])));
    }
    const evidence = document.createElement("details");
    evidence.append(text("summary", "Source evidence"),
      text("p", view.source.provider + " · " + view.source.series_key),
      text("p", "Known by " + view.cutoff),
      text("p", "Input SHA-256 " + view.input_digest));
    if (view.unreported_periods !== null) evidence.append(text("p", view.unreported_periods + " unreported periods"));
    if (count) {
      const newest = view.observations.at(-1);
      evidence.append(text("p", "First seen " + newest.first_seen_at + " · Certified " + newest.certified_at),
        text("p", newest.observation.published_at ? "Published " + newest.observation.published_at
          : "Publication time unavailable. The cutoff uses local receipt and certification."),
        text("p", "Response SHA-256 " + newest.response_sha256));
    }
    if (view.source.source_page) {
      const link = text("a", "Source information");
      link.href = view.source.source_page;
      evidence.append(link);
    }
    target.append(evidence);
    get("result").hidden = false;
  }

  async function show(workspace, id, cutoff) {
    const { state } = await readWorkspace(workspace);
    const history = (state.custom_sources ?? []).find(({ source }) => source.id === id);
    if (!history) throw new Error("Choose a saved source.");
    const view = await run({ action: "custom_source_view", history, cutoff: cutoff || null });
    if (currentWorkspace() === workspace && get("picker").value === id) render(view);
  }

  async function getChecked(source, file, headers, started) {
    const { url } = await run({ action: "custom_source_address", source });
    const opts = { accept: source.format === "csv" ? "text/csv" : "application/json", headers, limit };
    if (file && (!file.size || file.size > limit)) throw new Error("Choose a CSV or JSON file under 2 MiB.");
    const payload = file ? new Uint8Array(await file.arrayBuffer()) : await providerBytes(url, opts);
    return { options: { source, started_at: date(started), received_at: date(Math.max(started, Date.now())), save: false }, payload };
  }

  async function save(workspace, checked) {
    const id = checked.options.source.id;
    const saved = await updateWorkspace(workspace, async (state) => {
      const histories = state.custom_sources ?? [];
      const index = histories.findIndex(({ source }) => source.id === id);
      const next = await run({ action: "check_custom_source", payload: checked.payload,
        options: { ...checked.options, previous: histories[index] ?? null, save: true } });
      if (index < 0) histories.push(next.history);
      else histories[index] = next.history;
      state.custom_sources = histories;
      return next;
    });
    if (workspace === currentWorkspace()) {
      await sourceList(workspace, id);
      if (workspace === currentWorkspace()) render(saved.view);
    }
    return saved.inserted + " new or revised observations saved.";
  }

  function beginSettings(treasury, control) {
    void work("Opening source settings…", async () => {
      const workspace = currentWorkspace();
      const source = await run({ action: "custom_source_defaults", treasury });
      if (currentWorkspace() === workspace) {
        pending = undefined;
        get("preview").hidden = true;
        showSettings(source);
      }
    }, control);
  }

  get("treasury").addEventListener("click", (event) => beginSettings(true, event.currentTarget));
  get("new").addEventListener("click", (event) => beginSettings(false, event.currentTarget));
  get("format").addEventListener("change", () => { get("path-field").hidden = get("format").value === "csv"; });
  get("settings").addEventListener("submit", (event) => {
    event.preventDefault();
    void work("Checking the source response…", async () => {
      const workspace = currentWorkspace();
      pending = undefined;
      get("preview").hidden = true;
      const file = event.submitter?.value === "file" ? get("file").files[0] : null;
      if (event.submitter?.value === "file" && !file) throw new Error("Choose a downloaded CSV or JSON file.");
      const checked = await getChecked(settings(), file, file ? {} : accessHeader(), Date.now());
      const preview = await run({ action: "check_custom_source", ...checked });
      if (workspace !== currentWorkspace()) return;
      pending = { workspace, checked };
      const unit = unitLabel(checked.options.source.unit);
      const caption = preview.selected_rows + " of " + preview.checked_rows + " rows selected · "
        + preview.missing_values + " blank values · " + preview.first_period + " to " + preview.latest_period;
      get("sample").replaceChildren(text("p", caption),
        table("Sample from the response", ["Period", unit], preview.sample.map((row) => [row.period, valueLabel(row)])));
      if (preview.unreported_periods !== null)
        get("sample").append(text("p", preview.unreported_periods + " unreported periods inside the date range"));
      get("preview").hidden = false;
      return "Preview ready. Check the dates and values, then save the source.";
    }, event.submitter);
  });

  get("save").addEventListener("click", (event) => {
    void work("Saving the checked response…", async () => {
      if (!pending || pending.workspace !== currentWorkspace()) throw new Error("Preview this source again.");
      const answer = await save(pending.workspace, pending.checked);
      pending = undefined;
      get("preview").hidden = true;
      get("cutoff").value = "";
      return answer;
    }, event.currentTarget);
  });

  get("view").addEventListener("submit", (event) => {
    event.preventDefault();
    void work("Opening the saved source…", () => show(currentWorkspace(), get("picker").value, get("cutoff").value.trim()), event.submitter);
  });
  get("picker").addEventListener("change", () => {
    get("secret").value = "";
    get("result").hidden = true;
    result = undefined;
    void work("Opening the saved source…", () => show(currentWorkspace(), get("picker").value, get("cutoff").value.trim()));
  });

  get("refresh").addEventListener("click", (event) => {
    void work("Refreshing the saved source…", async () => {
      const workspace = currentWorkspace();
      const id = get("picker").value;
      const started = Date.now();
      const headers = accessHeader();
      const { state } = await readWorkspace(workspace);
      const source = (state.custom_sources ?? []).find(({ source }) => source.id === id)?.source;
      if (!source) throw new Error("Choose a saved source.");
      let checked;
      try {
        checked = await getChecked(source, null, headers, started);
        await run({ action: "check_custom_source", ...checked });
      } catch (error) {
        const health = [401, 403].includes(error.status) ? "credentials_required"
          : checked ? "rejected" : "unavailable";
        const failure = await updateWorkspace(workspace, async (state) => {
          const index = (state.custom_sources ?? []).findIndex(({ source }) => source.id === id);
          if (index < 0) return null;
          const updated = await run({ action: "custom_source_failure", history: state.custom_sources[index],
            health, started_at: date(started) });
          state.custom_sources[index] = updated.history;
          return updated.view;
        });
        if (failure && currentWorkspace() === workspace && get("picker").value === id) {
          get("cutoff").value = "";
          render(failure);
        }
        throw error;
      }
      if (currentWorkspace() === workspace) get("cutoff").value = "";
      return save(workspace, checked);
    }, event.currentTarget);
  });

  get("json").addEventListener("click", () => {
    if (result) download(result.source.id + ".json", JSON.stringify(result, null, 2), "application/json");
  });
  get("csv").addEventListener("click", (event) => {
    void work("Preparing CSV…", async () => {
      const view = result;
      if (!view) return;
      const { state } = await readWorkspace(currentWorkspace());
      const history = (state.custom_sources ?? []).find(({ source }) => source.id === view.source.id);
      if (!history) throw new Error("Open a saved source first.");
      const { csv } = await run({ action: "custom_source_view", history, cutoff: view.cutoff, csv: true });
      download(view.source.id + ".csv", csv, "text/csv");
      return "CSV is ready.";
    }, event.currentTarget);
  });

  if (document.modelContext?.registerTool) {
    const tool = {
      name: "beacon_preview_source",
      description: "Check a provided CSV or JSON response against explicit source settings offline and return row coverage, values and source evidence.",
      inputSchema: {
        type: "object", additionalProperties: false, required: ["settings_json", "response"],
        properties: { settings_json: { type: "string" }, response: { type: "string" } },
      },
      async execute({ settings_json, response }) {
        const source = toolJson(settings_json, "source settings", 8192);
        if (typeof response !== "string" || response.length > limit) throw new Error("Provide a response under 2 MiB.");
        const payload = new TextEncoder().encode(response);
        if (payload.length > limit) throw new Error("Provide a response under 2 MiB.");
        const at = date(Date.now());
        const result = await run({ action: "check_custom_source", payload,
          options: { source, started_at: at, received_at: at, save: false } });
        return { content: [{ type: "text", text: JSON.stringify(result) }] };
      },
    };
    try { Promise.resolve(document.modelContext.registerTool(tool)).catch(() => {}); } catch { /* Optional browser feature */ }
  }

  return {
    open() {
      void work("", async () => {
        const workspace = currentWorkspace();
        const histories = await sourceList(workspace, get("picker").value);
        if (histories.length) await show(workspace, get("picker").value, get("cutoff").value.trim());
      });
    },
    clear() {
      pending = undefined;
      result = undefined;
      for (const id of ["saved", "result", "preview", "settings", "access"]) get(id).hidden = true;
      for (const id of ["cutoff", "secret", "file"]) get(id).value = "";
    },
  };
}

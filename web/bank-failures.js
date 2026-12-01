import { providerBytes } from "./provider.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (name) => document.getElementById("bank-failures-" + name);
const pageSize = 20;
const money = new Intl.NumberFormat("en-US", { maximumFractionDigits: 2 });

function element(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}

function amount(value) {
  if (value == null) return "Unavailable";
  return Math.abs(value) >= 1e9 ? "USD " + money.format(value / 1e9) + " billion"
    : "USD " + money.format(value / 1e6) + " million";
}

function closure(event) {
  const row = element("li");
  const details = element("details");
  details.append(element("summary", event.closed_on + " · " + event.name));
  details.append(element("small", event.city + ", " + event.state));
  if (event.certificate != null) details.append(element("small", "FDIC certificate " + event.certificate));
  if (event.fund != null) details.append(element("small", "Resolution fund " + event.fund));
  if (event.acquiring_institution) details.append(element("small", "Acquirer · " + event.acquiring_institution));
  if (event.bankfind) {
    for (const [label, key] of [
      ["Last reported assets", "last_assets_usd"],
      ["Last reported deposits", "last_deposits_usd"],
      ["Estimated resolution loss", "estimated_loss_usd"],
    ]) details.append(element("small", label + " · " + amount(event.bankfind[key])));
  } else {
    details.append(element("small", "BankFind figures are still unavailable for this closure."));
  }
  row.append(details);
  return row;
}

export function bankFailures({ run, download, perform, currentWorkspace }) {
  let sequence = 0;
  let view;
  let shown = pageSize;
  let state = "";
  let sources;

  async function descriptors() {
    if (!sources) sources = await run({ action: "bank_failure_sources" });
    get("bankfind").href = sources.bankfind;
    get("closure-list").href = sources.closures;
    return sources;
  }

  function settings() {
    const year = get("year").value;
    return { state: state || null, from: year ? year + "-01-01" : null, through: year ? year + "-12-31" : null };
  }

  function byYear() {
    const year = get("year").value;
    return (view?.events ?? []).filter((event) => !year || event.closed_on.startsWith(year + "-"));
  }

  function renderRows() {
    const events = byYear().filter((event) => !state || event.state === state);
    get("list").replaceChildren(...events.slice(0, shown).map(closure));
    get("more").hidden = events.length <= shown;
    get("exports").hidden = !view?.receipt;
    get("selection").textContent = events.length + " closures in this view";
    get("controls").hidden = !view?.receipt;
    return events;
  }

  function selectState(value) {
    state = value;
    get("state").value = state;
    shown = pageSize;
    for (const button of get("map").querySelectorAll("button")) {
      button.setAttribute("aria-pressed", String(button.dataset.state === state));
    }
    renderRows();
  }

  function renderMap() {
    get("map").replaceChildren();
    if (!view?.receipt || !sources) return;
    const counts = new Map();
    for (const row of byYear()) counts.set(row.state, (counts.get(row.state) ?? 0) + 1);
    for (const code of sources.tiles.flat()) {
      if (!code) { get("map").append(element("span")); continue; }
      const count = counts.get(code) ?? 0;
      const button = element("button");
      button.type = "button";
      button.dataset.state = code;
      button.dataset.active = String(count > 0);
      button.setAttribute("aria-pressed", String(code === state));
      button.setAttribute("aria-label", code + " · " + count + " closures");
      button.append(element("strong", code), element("small", count));
      button.addEventListener("click", () => selectState(state === code ? "" : code));
      get("map").append(button);
    }
  }

  async function inspect(id) {
    const current = ++sequence;
    const [workspace] = await Promise.all([readWorkspace(id), descriptors()]);
    const cutoff = get("cutoff").value.trim() || null;
    const result = await run({
      action: "inspect_bank_failures", history: workspace.state.bank_failures ?? null, cutoff,
    });
    if (current !== sequence || id !== currentWorkspace()) return;
    view = result;
    shown = pageSize;
    const lastYear = get("year").value;
    const years = [...new Set(view.events.map((event) => event.closed_on.slice(0, 4)))];
    const states = [...new Set(sources.tiles.flat().filter(Boolean).concat(view.events.map((event) => event.state)))].sort();
    get("year").replaceChildren(new Option("All closing years", ""), ...years.map((year) => new Option(year, year)));
    get("year").value = years.includes(lastYear) ? lastYear : "";
    get("state").replaceChildren(new Option("All headquarters", ""), ...states.map((code) => new Option(code, code)));
    get("state").value = state;
    const receipt = view.receipt;
    const summary = receipt
      ? receipt.events + " verified closure records · Edition received " + receipt.received_at
      : (cutoff ? "This workspace had no FDIC edition by that cutoff." : "Refresh the FDIC records or import the source files to get started.");
    get("summary").textContent = summary;
    get("coverage").textContent = receipt ? "BankFind matched " + receipt.matched_events + " of "
      + receipt.closure_list_events + " closure-list records. BankFind index dated " + receipt.bankfind_index_created_at + "." : "";
    get("checksum").textContent = receipt?.content_sha256 ?? "";
    renderMap();
    renderRows();
  }

  async function save(id, closures, bankfind) {
    const outcome = await updateWorkspace(id, async (workspace) => {
      const result = await run({ action: "accept_bank_failures", history: workspace.bank_failures ?? null, closures, bankfind });
      if (!result.changed) return null;
      workspace.bank_failures = result.history;
      return true;
    });
    if (id === currentWorkspace()) {
      get("cutoff").value = "";
      await inspect(id);
    }
    return outcome ? "Saved a checked FDIC edition." : "The FDIC records match the saved edition.";
  }

  get("refresh").addEventListener("click", ({ currentTarget }) => {
    const id = currentWorkspace();
    void perform("bank-failures-status", "Checking both FDIC sources…", async () => {
      const options = await descriptors();
      const [closures, bankfind] = await Promise.all([
        providerBytes(options.closures, { accept: "text/csv", limit: options.closures_limit }),
        providerBytes(options.bankfind, { accept: "application/json", limit: options.bankfind_limit }),
      ]);
      return save(id, closures, bankfind);
    }, currentTarget);
  });
  get("import").addEventListener("submit", (event) => {
    event.preventDefault();
    const id = currentWorkspace();
    const closures = get("closures-file").files[0];
    const bankfind = get("bankfind-file").files[0];
    void perform("bank-failures-status", "Checking the FDIC files…", async () => {
      const options = await descriptors();
      if (!closures || !bankfind || closures.size > options.closures_limit || bankfind.size > options.bankfind_limit) {
        throw new Error("Choose the original FDIC closure CSV and BankFind JSON response.");
      }
      const [csv, json] = await Promise.all([closures.arrayBuffer(), bankfind.arrayBuffer()]);
      return save(id, new Uint8Array(csv), new Uint8Array(json));
    }, event.submitter);
  });
  get("query").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("bank-failures-status", "Reading the saved edition…", () => inspect(currentWorkspace()), event.submitter);
  });
  get("state").addEventListener("change", ({ target }) => { selectState(target.value); });
  get("year").addEventListener("change", () => { shown = pageSize; renderMap(); renderRows(); });
  get("more").addEventListener("click", () => { shown += pageSize; renderRows(); });
  get("json").addEventListener("click", () => {
    if (view?.receipt) download("beacon-bank-failures.json", JSON.stringify({ ...view, events: renderRows() }, null, 2), "application/json");
  });
  get("csv").addEventListener("click", ({ currentTarget }) => {
    const id = currentWorkspace();
    const selected = view;
    const filters = settings();
    if (!selected?.receipt) return;
    void perform("bank-failures-status", "Preparing the selected closures…", async () => {
      const { state: saved } = await readWorkspace(id);
      const result = await run({
        action: "inspect_bank_failures", history: saved.bank_failures, cutoff: selected.known_by, csv: true, ...filters,
      });
      if (id !== currentWorkspace() || result.receipt?.content_sha256 !== selected.receipt.content_sha256) {
        throw new Error("The workspace changed. Reopen the saved edition before exporting.");
      }
      download("beacon-bank-failures.csv", result.csv, "text/csv");
      return "CSV prepared.";
    }, currentTarget);
  });

  return {
    open() {
      return inspect(currentWorkspace()).catch((error) => {
        get("status").textContent = error.message;
        get("status").classList.add("error");
      });
    },
    clear() {
      ++sequence;
      state = "";
      view = undefined;
      get("query").reset();
      get("import").reset();
      get("year").replaceChildren(new Option("All closing years", ""));
      get("state").replaceChildren(new Option("All headquarters", ""));
      for (const name of ["summary", "coverage", "checksum", "status"]) get(name).textContent = "";
      get("status").classList.remove("error");
      renderMap();
      renderRows();
    },
  };
}

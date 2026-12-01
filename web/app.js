import { readWorkspace, saveWorkspace, updateWorkspace, workspaces } from "./workspace.js";
import { monitoring } from "./monitor.js";
import { connectEngine } from "./client.js";
import { jobQueue } from "./jobs.js";
import { legacyArchives } from "./legacy.js";
import { networkPanel } from "./network.js";
import { assistantConnections } from "./assistant.js";
import { scenarioResult } from "./scenario-results.js";
import { portfolioResult } from "./portfolio.js";
import { releaseHistory } from "./releases.js";
import { filingHistory } from "./filings.js";
import { gdpHistory } from "./bea.js";
import { bankFailures } from "./bank-failures.js";
import { providerBytes } from "./provider.js";
import { recordsView } from "./records.js";
import { fundingInputs, fundingShockInputs, liquidityWorkbench } from "./liquidity.js";
import { outlookStudy } from "./outlook.js";
import { monthlyWorkbench } from "./monthly.js";
import { fedBorrowing } from "./fed-borrowing.js";
import { weeklyFunding } from "./weekly-funding.js";
import { remoteTools } from "./mcp-panel.js";
import { companionPanel } from "./companion.js";
import { sourceCatalogue } from "./sources.js";
import { customSources } from "./custom-sources.js";
import { calculate, calculationInputs, scenarioReplayInputs, toolJson } from "./calculation-tools.js";

const get = (id) => document.getElementById(id);
const { run } = connectEngine();
const reports = new Map();
let monthlyArchives = [];
let workspaceId = "default";
let intendedFeed;

const pages = Array.from(document.querySelectorAll("main > section"));
const monitor = monitoring({ run, currentWorkspace: () => workspaceId, perform, status });
const sources = sourceCatalogue({ run, perform, currentWorkspace: () => workspaceId, useBIS, openFeed, importRemote });
const custom = customSources({ run, perform, download, currentWorkspace: () => workspaceId });
const releases = releaseHistory({ run, currentWorkspace: () => workspaceId, perform });
const filings = filingHistory({ run, currentWorkspace: () => workspaceId, perform });
const gdp = gdpHistory({ run, download, perform, currentWorkspace: () => workspaceId });
const failures = bankFailures({ run, download, perform, currentWorkspace: () => workspaceId });
const queue = jobQueue({ run, currentWorkspace: () => workspaceId, perform, status, showResult: showJobResult });
const archives = legacyArchives({ run, currentWorkspace: () => workspaceId, perform, download });
const dataMap = networkPanel(get("data-map"), run);
const studyMap = networkPanel(get("study-map"), run, true);
const estimatedMap = networkPanel(get("scenario-map"), run);
const liquidity = liquidityWorkbench({ run, perform, download, currentWorkspace: () => workspaceId });
outlookStudy({ run, perform, download });
const monthly = monthlyWorkbench({ run, perform, download, currentWorkspace: () => workspaceId });
const borrowing = fedBorrowing({ run, download, currentWorkspace: () => workspaceId });
const weekly = weeklyFunding({ run, download, currentWorkspace: () => workspaceId });
remoteTools({ perform, download, saveDataset: (files) => saveDataset(workspaceId, files) });
companionPanel({ perform, download });
const assistant = assistantConnections({ run, currentWorkspace: () => workspaceId, perform, showStudy, fitFunding: liquidity.fitFunding });
function navigate() {
  const hash = location.hash.slice(1);
  const id = hash === "training" ? "liquidity" : hash;
  const page = pages.find((item) => item.id === id) ?? get("data");
  for (const item of pages) item.hidden = item !== page;
  for (const link of document.querySelectorAll("nav a")) {
    if (link.hash === "#" + page.id) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (page.id === "scenarios" && !get("models").children.length) void loadModels();
  if (page.id === "sources") void sources.open();
  if (page.id === "custom-sources") void custom.open();
  if (page.id === "monthly-forecast") monthly.open();
  if (page.id === "monitoring") {
    const feed = intendedFeed;
    intendedFeed = undefined;
    void monitor.open(feed);
  }
  if (page.id === "releases") void releases.open();
  if (page.id === "filings") void filings.open();
  if (page.id === "gdp-history") void gdp.open();
  if (page.id === "bank-failures") void failures.open();
  if (page.id === "jobs") void queue.open();
  if (page.id === "liquidity") void liquidity.open();
  if (page.id === "fed-borrowing") void borrowing.open();
  if (page.id === "weekly-funding") void weekly.open();
  if (page.id === "workspace") void archives.open();
}
function openFeed(id) {
  if (location.hash === "#monitoring") void monitor.open(id);
  else {
    intendedFeed = id;
    location.hash = "monitoring";
  }
}
window.addEventListener("hashchange", navigate);
navigate();

function element(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}

function status(id, text, error = false) {
  const node = get(id);
  node.classList.toggle("error", error);
  node.textContent = text;
}

async function perform(id, working, task, control) {
  status(id, working);
  if (control) { control.disabled = true; control.setAttribute("aria-busy", "true"); }
  try {
    status(id, await task() ?? "");
  } catch (error) {
    status(id, error.message, true);
  } finally {
    if (control) { control.disabled = false; control.removeAttribute("aria-busy"); }
  }
}

const dollars = new Intl.NumberFormat("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
const units = new Intl.NumberFormat("en-US", { maximumFractionDigits: 4 });
const regionNames = new Intl.DisplayNames(["en"], { type: "region" });
const money = (amount, study) => study ? dollars.format(amount / 1e9) : units.format(amount);

function payments(id, report, study) {
  const currency = study ? "billion USD" : report.inputs.manifest.network.unit;
  const table = element("table");
  const caption = table.createCaption();
  caption.className = "mobile-units";
  caption.textContent = "Amounts in " + (study ? "billions of US dollars" : currency);
  const heading = table.createTHead().insertRow();
  const columns = [study ? "System" : "Institution", "Owes", "Paid", "Unpaid"];
  for (const [index, label] of columns.entries()) {
    const cell = element("th", label);
    cell.scope = "col";
    if (index > 0) {
      const unit = element("span", " (" + currency + ")");
      unit.className = "column-unit";
      cell.append(unit);
    }
    heading.append(cell);
  }
  const result = report.result;
  const body = table.createTBody();
  const sorted = result.institutions.slice().sort((left, right) =>
    right.shortfall - left.shortfall || left.institution.localeCompare(right.institution));
  for (const row of sorted) {
    const tr = body.insertRow();
    const name = element("th", study ? regionNames.of(row.institution) : row.institution);
    name.scope = "row";
    tr.append(name);
    tr.insertCell().textContent = money(row.nominal, study);
    tr.insertCell().textContent = money(row.paid, study);
    const unpaid = tr.insertCell();
    unpaid.textContent = money(row.shortfall, study);
    unpaid.classList.toggle("loss", row.defaulted);
  }
  const total = table.createTFoot().insertRow();
  const label = element("th", "Total");
  label.scope = "row";
  total.append(label);
  for (const amount of [result.total_nominal, result.total_paid, result.total_shortfall]) {
    total.insertCell().textContent = money(amount, study);
  }
  get(id).replaceChildren(table);
}

function detailsList(parent, fields) {
  const list = element("dl");
  list.className = "facts";
  for (const [label, value, mono] of fields) {
    const row = element("div");
    const detail = element("dd");
    detail.append(mono ? element("code", value) : document.createTextNode(value));
    row.append(element("dt", label), detail);
    list.append(row);
  }
  parent.replaceChildren(list);
}

function showProof(id, report) {
  const fields = [
    ["Known by (UTC)", report.inputs.as_of],
    ["Provider publication", report.inputs.network?.data.published_at ?? "Unknown"],
    ["First receipt", report.inputs.network?.receipt.first_seen_at ?? "Unavailable"],
    ["Input checksum", report.certificate.input_digest, true],
  ];
  if (report.result) {
    fields.push(["Remaining error", report.result.residual_max_abs.toExponential(3) + " " + report.inputs.manifest.network.unit]);
    fields.push(["Calculation checksum", report.scenario_digest, true]);
  }
  detailsList(get(id), fields);
}

for (const [id, fundingFreeze] of [["baseline", false], ["freeze", true]]) {
  const button = get(id);
  button.addEventListener("click", () => perform("study-status", "Calculating payments…", async () => {
    await showStudy(fundingFreeze);
  }, button));
}

async function showStudy(fundingFreeze) {
  const report = await run({ action: "study", funding_freeze: fundingFreeze });
  reports.set("study", report);
  const id = fundingFreeze ? "freeze" : "baseline";
  const shortfall = report.result.total_shortfall;
  const failures = report.result.institutions.filter((row) => row.defaulted).length;
  const unpaid = get(id + "-unpaid");
  unpaid.textContent = money(shortfall, true) + " billion USD";
  unpaid.classList.toggle("loss", failures > 0);
  get(id + "-note").textContent = failures > 0
    ? "unpaid · " + failures + " of " + report.result.institutions.length + " systems fell short"
    : "unpaid · All systems settled";
  const caseName = fundingFreeze ? "France funding freeze" : "Baseline";
  const steps = report.result.iterations;
  get("selected-study").textContent = caseName + " · Calculated on this device in " + steps + " " + (steps === 1 ? "step" : "steps");
  get("study-result").hidden = false;
  payments("study-table", report, true);
  showProof("study-proof", report);
  studyMap.update(mapInput(report));
  return report;
}

function download(name, content, mime) {
  const url = URL.createObjectURL(new Blob([content], { type: mime }));
  const link = element("a");
  link.href = url;
  link.download = name;
  document.body.append(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

for (const control of document.querySelectorAll("[data-download]")) {
  control.addEventListener("click", () => {
    const [view, kind] = control.dataset.download.split(":");
    const report = reports.get(view);
    if (!report) return;
    const name = report.inputs.manifest.dataset_id;
    if (kind === "json") download(name + "-result.json", JSON.stringify(report, null, 2), "application/json");
    else void perform(view === "study" ? "study-status" : "data-status", "Preparing the report…", async () => {
      if (kind === "csv") {
        const { csv } = await run({ action: "csv", result: report });
        download(name + "-payments.csv", csv, "text/csv");
      } else {
        const bytes = await run({ action: "render_report", format: kind, result: report });
        const mime = kind === "pdf" ? "application/pdf" : "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
        download(name + "-report." + kind, bytes, mime);
      }
    }, control);
  });
}

async function fileText(id, optional = false) {
  const file = get(id).files[0];
  if (!file && optional) return null;
  if (!file) throw new Error("Choose the required file.");
  if (file.size > 32 * 1024 * 1024) throw new Error("Choose a file smaller than 32 MiB for the browser preview.");
  return file.text();
}

async function fileJson(id, optional = false) {
  const text = await fileText(id, optional);
  return text === null ? null : JSON.parse(text);
}

async function loadWorkspace(selectedDataset) {
  const all = await workspaces();
  const current = all.find(({ id }) => id === workspaceId);
  const picker = get("workspace-picker");
  picker.replaceChildren(...all.map(({ id, title }) => new Option(title, id, false, id === workspaceId)));
  const dataset = get("dataset");
  monthlyArchives = current?.monthly_fits ?? [];
  get("archived-monthly").hidden = monthlyArchives.length === 0;
  get("archived-monthly-pick").replaceChildren(...monthlyArchives.map((report, index) =>
    new Option((report.input.series.name ?? report.input.series.series_key ?? "Monthly series") + " · " + report.train_through, String(index))));
  const available = current?.state.datasets ?? [];
  const selected = selectedDataset ?? (available.length === 1 ? available[0].manifest.dataset_id : "");
  dataset.replaceChildren(new Option("Choose a dataset", ""), ...available.map(({ manifest }) =>
    new Option(manifest.title, manifest.dataset_id, false, manifest.dataset_id === selected)));
  get("dataset-import").open = available.length === 0;
}

get("cutoff").value = new Date().toISOString().slice(0, 10);
void loadWorkspace().catch((error) => status("workspace-status", error.message, true));
get("workspace-picker").addEventListener("change", async ({ target }) => {
  workspaceId = target.value;
  clearDataView();
  monitor.clear();
  custom.clear();
  monthly.clear();
  releases.clear();
  filings.clear();
  gdp.clear();
  failures.clear();
  liquidity.clear();
  borrowing.clear();
  weekly.clear();
  void archives.open();
  assistant.clear();
  try { await loadWorkspace(); } catch (error) { status("workspace-status", error.message, true); }
  if (location.hash === "#filings") void filings.open();
  if (location.hash === "#gdp-history") void gdp.open();
  if (location.hash === "#bank-failures") void failures.open();
  if (location.hash === "#fed-borrowing") void borrowing.open();
  if (location.hash === "#weekly-funding") void weekly.open();
});

const datasetFiles = ["manifest", "observations", "exposures"];

async function useBIS(workspace) {
  const dataset = await run({ action: "study_dataset" });
  const id = dataset.manifest.dataset_id;
  await updateWorkspace(workspace, (state) => {
    if (state.datasets.some(({ manifest }) => manifest.dataset_id === id)) return null;
    state.datasets.push(dataset);
  });
  if (workspace !== workspaceId) return;
  await loadWorkspace(id);
  clearDataView();
  status("import-status", "The certified March 2023 BIS dataset is ready.");
  location.hash = "data";
  return "Saved the March 2023 study.";
}

async function importRemote(workspace, addresses) {
  const parts = [];
  for (const address of addresses) parts.push(await providerBytes(address, { limit: 32 * 1024 * 1024 }));
  return saveDataset(workspace, parts);
}

async function saveDataset(workspace, [manifest, observations, exposures]) {
  let document;
  try { document = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(manifest)); }
  catch { throw new Error("The dataset settings must be valid UTF-8 JSON."); }
  const id = document?.dataset_id;
  if (typeof id !== "string" || !id) throw new Error("The dataset settings need a dataset ID.");
  const summary = await updateWorkspace(workspace, async (state) => {
    const index = state.datasets.findIndex((dataset) => dataset.manifest.dataset_id === id);
    const previous = state.datasets[index] ?? null;
    const result = await run({ action: "import_csv", manifest, observations, exposures, previous });
    if (index < 0) state.datasets.push(result.dataset);
    else state.datasets[index] = result.dataset;
    return result.summary;
  });
  if (workspace === workspaceId) {
    await loadWorkspace(id);
    clearDataView();
    const observations = summary.inserted_observations;
    const networks = summary.inserted_network_editions;
    return "Checked and saved " + observations + (observations === 1 ? " observation" : " observations")
      + " and " + networks + (networks === 1 ? " network version. " : " network versions. ")
      + summary.already_present + " already saved.";
  }
}

get("import-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const workspace = workspaceId;
  void perform("import-status", "Checking the three files…", async () => {
    const files = datasetFiles.map((id) => get(id).files[0]);
    if (files.some((file) => !file || file.size > 32 * 1024 * 1024)) {
      throw new Error("Choose all three files. Each can be up to 32 MiB.");
    }
    const parts = await Promise.all(files.map(async (file) => new Uint8Array(await file.arrayBuffer())));
    return saveDataset(workspace, parts);
  }, event.submitter);
});

get("remote-import").addEventListener("submit", (event) => {
  event.preventDefault();
  const workspace = workspaceId;
  void perform("import-status", "Fetching and checking the three files…", async () => {
    const addresses = datasetFiles.map((id) => {
      const address = new URL(get(id + "-url").value.trim());
      if (address.protocol !== "https:" || address.username || address.password) {
        throw new Error("Use an HTTPS address with no username or password in it.");
      }
      return address;
    });
    return importRemote(workspace, addresses);
  }, event.submitter);
});

function clearDataView() {
  get("data-evidence").hidden = true;
  get("data-result").hidden = true;
  get("data-proof").replaceChildren(element("p", "Inspect a dataset to read its cutoff and receipt."));
  get("data-status").textContent = "";
  reports.delete("data");
}

get("dataset").addEventListener("change", clearDataView);

get("dataset-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const action = event.submitter?.value ?? "inspect";
  const requestedWorkspace = workspaceId;
  const selectedDataset = get("dataset").value;
  const cutoff = get("cutoff").value;
  clearDataView();
  void perform("data-status", "Checking the data at this cutoff…", async () => {
    const workspace = await readWorkspace(requestedWorkspace);
    const dataset = workspace.state.datasets.find((item) => item.manifest.dataset_id === selectedDataset);
    if (!dataset) throw new Error("Choose a saved dataset first.");
    const institution = get("override-bank").value.trim();
    const cash = get("override-cash");
    if (action !== "inspect" && Boolean(institution) !== Boolean(cash.value)) {
      throw new Error("Enter both an institution ID and starting cash, or leave both blank.");
    }
    const starting_cash = institution ? { institution, amount: cash.valueAsNumber } : null;
    if (action === "queue") {
      await queue.add(workspace.id, { dataset, cutoff, starting_cash });
      if (workspace.id === workspaceId) location.hash = "jobs";
      return "Clearing job saved.";
    }
    const report = await run(action === "inspect"
      ? { action, dataset, cutoff }
      : { action, dataset, cutoff, starting_cash });
    if (workspace.id !== workspaceId || selectedDataset !== get("dataset").value) return;
    if (!report.result) {
      showDataEvidence(report);
      const count = report.inputs.observations.length;
      return count + " observations available. " + (report.inputs.network
        ? report.inputs.network.data.liabilities.length + " exposure links are available."
        : "No certified payment network was available by this cutoff.");
    }
    showDataResult(report);
    if (!report.result.converged) return "The calculation did not settle. Check the remaining error before using these payments.";
  }, event.submitter);
});

function mapInput(report) {
  return {
    links: report.inputs.network.data.liabilities,
    scope: report.inputs.manifest.dataset_id,
    cutoff: report.inputs.as_of,
  };
}

function showDataEvidence(report) {
  showProof("data-proof", report);
  recordsView(report.inputs);
  if (report.inputs.network) dataMap.update(mapInput(report));
}

function showDataResult(report) {
  reports.set("data", report);
  get("data-result").hidden = false;
  get("data-total").textContent = money(report.result.total_shortfall, false) + " " + report.inputs.manifest.network.unit + " unpaid";
  payments("data-table", report, false);
  showDataEvidence(report);
}

async function loadModels() {
  try {
    const cards = await run({ action: "models" });
    for (const card of cards) {
      const details = element("details");
      details.append(
        element("summary", card.name),
        element("small", (card.availability === "fit_locally" ? "Fit locally" : "Original model under review") + " · " + card.version),
        element("p", card.purpose),
        element("p", card.method),
        element("p", card.training_data),
        element("p", card.evaluation),
        element("p", card.limitations),
        element("p", card.compute),
      );
      const link = element("a", "Read the model reference");
      link.href = card.reference;
      details.append(link);
      get("models").append(details);
    }
  } catch (error) {
    get("models").replaceChildren(element("p", error.message));
  }
}

const scenarioDrafts = new Map();
let scenarioKind = get("method").value;
const draft = (id) => get(id).value.trim();
let scenarioRun = 0;
let queuedScenarioFiles;
get("sources-use-eba-portfolio").addEventListener("click", () => {
  const method = get("method");
  method.value = "portfolio_overlap";
  method.dispatchEvent(new Event("change"));
  location.hash = "scenarios";
});
get("method").addEventListener("change", ({ target }) => {
  scenarioRun++;
  scenarioDrafts.set(scenarioKind, [draft("scenario-content"), draft("scenario-settings")]);
  scenarioKind = target.value;
  const [input, settings] = scenarioDrafts.get(scenarioKind) ?? ["", ""];
  get("scenario-content").value = input;
  get("scenario-settings").value = settings;
  get("scenario-input").value = "";
  get("saved-fit-label").hidden = scenarioKind !== "forced_sales";
  get("scenario-settings-label").hidden = scenarioKind === "price_fit";
  get("scenario-result").hidden = true;
  status("scenario-status", "");
});

get("scenario-template").addEventListener("click", ({ target }) =>
  perform("scenario-status", "Reading the editable template…", async () => {
    const kind = scenarioKind;
    const { input, settings } = await run({ action: "scenario_template", kind });
    if (scenarioKind !== kind) return;
    if (!draft("scenario-content") && !get("scenario-input").files.length) {
      get("scenario-content").value = JSON.stringify(input, null, 2);
    }
    if (!draft("scenario-settings") && settings) get("scenario-settings").value = JSON.stringify(settings, null, 2);
    get("scenario-content").focus();
    return "The editor is ready. Existing inputs were kept.";
  }, target));

function parseEditor(value, label) {
  if (new TextEncoder().encode(value).length > 16 * 1024 * 1024) {
    throw new Error(label + " must be smaller than 16 MiB.");
  }
  try { return JSON.parse(value); }
  catch { throw new Error(label + " contains invalid JSON."); }
}

get("scenario-form").addEventListener("submit", (event) => {
  event.preventDefault();
  const kind = scenarioKind;
  const inputText = draft("scenario-content");
  const settingsText = draft("scenario-settings");
  const revision = ++scenarioRun;
  get("scenario-result").hidden = true;
  void perform("scenario-status", "Running the selected calculation…", async () => {
    const [input, saved_fit] = await Promise.all([
      inputText ? parseEditor(inputText, "Input data") : fileJson("scenario-input", true),
      kind === "forced_sales" ? fileJson("saved-fit", true) : null,
    ]);
    const settings = settingsText && kind !== "price_fit" ? parseEditor(settingsText, "Calculation settings") : null;
    const report = await run({ action: "scenario", kind, input, saved_fit, settings });
    const fitCheck = kind === "price_fit" ? await run({ action: "check_price_fit", report }) : undefined;
    if (revision !== scenarioRun) return;
    showScenario(kind, report, fitCheck);
    return input === null ? "Calculation used the built-in dataset." : "Calculation used your inputs.";
  }, event.submitter);
});

get("scenario-run-case").addEventListener("click", ({ currentTarget }) => {
  const revision = ++scenarioRun;
  void perform("scenario-status", "Running the saved scenario inputs…", async () => {
    const saved = await fileJson("scenario-open-case");
    const report = await run({ action: "scenario_case", case: saved });
    const kind = saved.method;
    const fitCheck = kind === "price_fit" ? await run({ action: "check_price_fit", report }) : undefined;
    if (revision !== scenarioRun) return;
    openScenarioResult(kind, report, fitCheck);
    return "Saved scenario inputs recalculated.";
  }, currentTarget);
});

get("scenario-queue-case").addEventListener("click", ({ currentTarget }) => {
  const workspace = workspaceId;
  void perform("scenario-status", "Saving the exact scenario inputs…", async () => {
    const saved = await fileText("scenario-open-case");
    const id = await queue.addScenario(workspace, saved);
    if (workspaceId !== workspace) return;
    location.hash = "jobs";
    status("queue-status", "Job " + id + " saved with these inputs.");
    return "";
  }, currentTarget);
});

async function showJobResult(result, workspace) {
  const { method } = result;
  if (!method) {
    showDataResult(result.report);
    location.hash = "data";
    requestAnimationFrame(() => get("data-result").scrollIntoView());
    return;
  }
  const revision = ++scenarioRun;
  const report = JSON.parse(result.report_json);
  const fitCheck = method === "price_fit" ? await run({ action: "check_price_fit", report }) : undefined;
  if (workspaceId !== workspace || revision !== scenarioRun) return;
  openScenarioResult(method, report, fitCheck, result);
  location.hash = "scenarios";
  requestAnimationFrame(() => get("scenario-result").scrollIntoView());
}

function openScenarioResult(kind, report, fitCheck, files) {
  if (scenarioKind !== kind) {
    const method = get("method");
    method.value = kind;
    method.dispatchEvent(new Event("change"));
  }
  showScenario(kind, report, fitCheck, files);
}

function showScenario(kind, report, fitCheck, files) {
  reports.set("scenario", report);
  queuedScenarioFiles = files;
  get("scenario-details").textContent = files?.report_json ?? JSON.stringify(report, null, 2);
  const view = get("scenario-summary");
  if (kind === "portfolio_overlap") {
    portfolioResult(view, report, async (unwind, control) => {
      const revision = ++scenarioRun;
      await perform("scenario-status", "Checking the selected positions…", async () => {
        const settings = { ...report.case.settings, unwind };
        const result = await run({ action: "scenario", kind, input: report.case, settings });
        if (revision !== scenarioRun) return;
        showScenario(kind, result);
        get("scenario-summary").querySelector(".portfolio-holder-result").setAttribute("tabindex", "-1");
        get("scenario-summary").querySelector(".portfolio-holder-result").focus({ preventScroll: true });
        return "Holder check updated.";
      }, control);
    });
  } else {
    scenarioResult(view, kind, report, fitCheck);
  }
  get("scenario-map").hidden = kind !== "estimated_links";
  get("portfolio-pairs").hidden = kind !== "portfolio_overlap";
  get("scenario-result").hidden = false;
  if (kind === "estimated_links") updateEstimatedMap();
}

get("portfolio-pairs").addEventListener("click", ({ currentTarget }) => {
  const report = reports.get("scenario");
  if (scenarioKind !== "portfolio_overlap" || !report) return;
  void perform("scenario-status", "Verifying the result and writing CSV…", async () => {
    const { csv } = await run({ action: "portfolio_pairs", report });
    download("beacon-portfolio-pairs.csv", csv, "text/csv");
    return "The pairs file is ready.";
  }, currentTarget);
});

function updateEstimatedMap() {
  const report = reports.get("scenario");
  const method = get("estimated-map-kind").value;
  estimatedMap.update({ links: report[method].liabilities, scope: report.input_digest, cutoff: report.inputs.as_of });
}
get("estimated-map-kind").addEventListener("change", updateEstimatedMap);

get("scenario-download").addEventListener("click", () => {
  if (reports.has("scenario")) {
    const content = queuedScenarioFiles?.report_json ?? JSON.stringify(reports.get("scenario"), null, 2);
    download("beacon-scenario.json", content, "application/json");
  }
});

get("scenario-save-case").addEventListener("click", ({ currentTarget }) => {
  if (queuedScenarioFiles?.case_json) {
    download("beacon-scenario-inputs.json", queuedScenarioFiles.case_json, "application/json");
    return;
  }
  const report = reports.get("scenario");
  if (!report) return;
  const kind = scenarioKind;
  void perform("scenario-status", "Checking and saving the scenario inputs…", async () => {
    const prepared = await run({ action: "scenario_inputs", kind, report });
    download("beacon-scenario-inputs.json", JSON.stringify(prepared, null, 2), "application/json");
    return "Scenario inputs are ready.";
  }, currentTarget);
});

get("backup").addEventListener("click", ({ target }) => perform("workspace-status", "Verifying the local workspace…", async () => {
  const { state } = await readWorkspace(workspaceId);
  const archive = await run({ action: "backup", state });
  download("workspace.beacon-backup", JSON.stringify(archive, null, 2), "application/json");
  return "Workspace verified. The backup file is ready.";
}, target));

get("restore-form").addEventListener("submit", (event) => {
  event.preventDefault();
  void perform("workspace-status", "Checking the backup…", async () => {
    const archive = await run({ action: "verify_backup", archive: await fileJson("restore-file") });
    const id = crypto.randomUUID();
    const title = "Restored workspace " + archive.created_at.slice(0, 10);
    await saveWorkspace({ id, title, revision: 0, state: archive.state });
    workspaceId = id;
    clearDataView();
    monitor.clear();
    custom.clear();
    monthly.clear();
    releases.clear();
    filings.clear();
    gdp.clear();
    failures.clear();
    liquidity.clear();
    borrowing.clear();
    weekly.clear();
    void archives.open();
    assistant.clear();
    await loadWorkspace();
    return "Backup verified and opened as a separate workspace.";
  }, event.submitter);
});

get("archived-monthly-export").addEventListener("click", (event) => {
  const report = monthlyArchives[Number(get("archived-monthly-pick").value)];
  if (!report) return;
  void perform("replay-status", "Checking the archived monthly result…", async () => {
    const checked = await run({ action: "replay_monthly_fit", report });
    download("beacon-archived-monthly-fit.json", JSON.stringify(checked), "application/json");
    return "Archived report verified.";
  }, event.currentTarget);
});

get("replay-form").addEventListener("submit", (event) => {
  event.preventDefault();
  void perform("replay-status", "Checking inputs and replaying the result…", async () => {
    const report = await fileJson("replay-file");
    const kind = get("replay-method").value;
    const request = kind === "clear" ? { action: "replay", result: report }
      : kind === "forecast" ? { action: "replay_forecast", report }
      : kind === "outlook" ? { action: "replay_outlook_study", report }
      : kind === "liquidity" ? { action: "replay_liquidity", report }
        : kind === "monthly_fit" ? { action: "replay_monthly_fit", report }
        : { action: "replay_scenario", kind, report };
    await run(request);
    return "Verified. The calculation reproduced the saved result.";
  }, event.submitter);
});

if ("serviceWorker" in navigator) {
  void prepareOfflineApp();
}

async function prepareOfflineApp() {
  const service = navigator.serviceWorker;
  try {
    const registration = await service.register("./service-worker.js", { updateViaCache: "none" });
    const revealUpdate = () => {
      if (registration.waiting && service.controller) get("app-update").hidden = false;
    };
    const watch = () => registration.installing?.addEventListener("statechange", revealUpdate);
    revealUpdate();
    watch();
    registration.addEventListener("updatefound", watch);
    get("app-update-action").addEventListener("click", ({ target }) => {
      if (!registration.waiting) { location.reload(); return; }
      target.disabled = true;
      service.addEventListener("controllerchange", () => location.reload(), { once: true });
      registration.waiting.postMessage("activate-beacon-update");
    });
    await service.ready;
    get("offline-status").textContent = "The browser has saved the app for offline use.";
  } catch {
    get("offline-status").textContent = "This browser could not save the app for offline use.";
  }
}

async function registerPublicTools(context) {
  if (!context?.registerTool) return;
  const reply = (value) => ({ content: [{ type: "text", text: JSON.stringify(value) }] });
  const tools = [{
    name: "beacon_run_march_2023_study",
    description: "Run the public BIS March 2023 scenario with its baseline or the illustrative France funding freeze. Returns model outcomes and verification evidence.",
    inputSchema: {
      type: "object",
      properties: { scenario: { type: "string", enum: ["baseline", "france_funding_freeze"] } },
      required: ["scenario"],
      additionalProperties: false,
    },
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async ({ scenario }) => {
      if (scenario !== "baseline" && scenario !== "france_funding_freeze") {
        throw new Error("Choose the baseline or France funding freeze.");
      }
      location.hash = "study";
      const result = await showStudy(scenario === "france_funding_freeze");
      return reply({
        scenario, currency: "USD", cutoff: result.inputs.as_of, source: result.inputs.manifest.network.source,
        assumptions: result.inputs.manifest.network.terms, input_checksum: result.certificate.input_digest,
        result_checksum: result.scenario_digest, result: result.result,
      });
    },
  }, {
    name: "beacon_inspect_monitoring",
    description: "Read a saved official monitoring series in the current workspace by its exact UTC cutoff. Returns recent provider checks, certified values and the series checksum.",
    inputSchema: { type: "object", properties: { id: { type: "string" }, known_by: { type: "string" } },
      required: ["id", "known_by"], additionalProperties: false },
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async ({ id, known_by }) => reply(await monitor.receipt(id, known_by)),
  }, {
    name: "beacon_read_model_cards",
    description: "Read BEACON's public model cards and evaluation notes. Optionally choose a model by ID.",
    inputSchema: { type: "object", properties: { id: { type: "string" } }, additionalProperties: false },
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async ({ id } = {}) => reply(await run({ action: "models", id })),
  }, {
    name: "beacon_fit_forecast_study",
    description: "Fit the fixed three-indicator research study from explicitly supplied study inputs.",
    inputSchema: { type: "object", properties: { input_json: { type: "string" } },
      required: ["input_json"], additionalProperties: false },
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async ({ input_json }) => reply(await run({ action: "outlook_summary", input: toolJson(input_json, "study input") })),
  }, {
    name: "beacon_fit_funding",
    description: "Fit funding detectors on official public history for selected markets and inspect the score on a trading date.",
    inputSchema: fundingInputs,
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async (input) => reply(await liquidity.fitFunding(input)),
  }, {
    name: "beacon_test_funding_shock",
    description: "Compare a higher borrowing premium and lower volume on a scored date in the current funding report. Returns separate and combined scores using the same fitted forest and alert level.",
    inputSchema: fundingShockInputs,
    annotations: { readOnlyHint: true, untrustedContentHint: false },
    execute: async (input) => reply(await liquidity.testFundingShock(input)),
  }, {
    name: "beacon_calculate_scenario",
    description: "Run a BEACON scenario or fit price impact using the supplied JSON input. Returns calculation checksums and a result summary.",
    inputSchema: calculationInputs,
    annotations: { readOnlyHint: true, untrustedContentHint: true },
    execute: async ({ method, input_json, settings_json, saved_fit_json }) => reply(await calculate(run, method, {
      input: toolJson(input_json, "input"),
      settings: settings_json == null ? null : toolJson(settings_json, "settings"),
      saved_fit: saved_fit_json == null ? null : toolJson(saved_fit_json, "saved fit"),
    })),
  }, {
    name: "beacon_verify_scenario",
    description: "Recalculate an exported BEACON scenario report offline and return its verified summary and report checksum.",
    inputSchema: scenarioReplayInputs,
    annotations: { readOnlyHint: true, untrustedContentHint: true },
    execute: async ({ method, report_json }) => reply(await run({
      action: "scenario_replay_summary", kind: method, report: toolJson(report_json, "saved result"),
    })),
  }];
  for (const tool of tools) {
    await context.registerTool(tool);
  }
}

void registerPublicTools(document.modelContext ?? navigator.modelContext).catch((error) => {
  console.warn("Could not register the browser assistant tools.", error);
});

import { providerBytes } from "./provider.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const jsonLimit = 8 * 1024 * 1024;
const workbookLimit = 512 * 1024;
const pageSize = 16;
const get = (name) => document.getElementById("gdp-" + name);
const decimal = new Intl.NumberFormat("en-US", { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const notes = {
  income_unavailable: "BEA did not publish income.",
  income_growth_unavailable: "BEA did not publish income growth.",
  output_unchanged: "BEA did not open GDP for revision in this release.",
  output_unchanged_and_income_growth_unavailable: "BEA did not revise GDP or publish income growth.",
};

function el(tag, text) {
  const node = document.createElement(tag);
  if (text !== undefined) node.textContent = text;
  return node;
}

function estimate({ release, public_by, announcement_url, first_seen_at, workbook_read_at, workbook_updated_on, source_sha256 }) {
  const row = el("li");
  const title = release.stage[0].toUpperCase() + release.stage.slice(1);
  row.append(
    el("strong", release.quarter + " · " + title + " estimate"),
    el("small", "Released " + release.released_on),
    el("p", "Real GDP growth " + decimal.format(release.real_gdp_growth_annualized_pct) + "% annualized"),
    el("small", "GDP in current dollars · USD " + decimal.format(release.gdp_usd_billions) + " billion"),
  );
  if (release.gdi_usd_billions != null) {
    row.append(el("small", "GDI in current dollars · USD " + decimal.format(release.gdi_usd_billions) + " billion"));
  }
  if (release.real_gdi_growth_annualized_pct != null) {
    row.append(el("small", "Real GDI growth " + decimal.format(release.real_gdi_growth_annualized_pct) + "% annualized"));
  }
  if (release.note) row.append(el("small", notes[release.note]));
  const details = el("details");
  details.append(
    el("summary", "Release and receipt details"),
    el("small", "Public by " + public_by),
    el("small", "First seen in this workspace " + first_seen_at),
    el("small", "Workbook read " + workbook_read_at),
    el("small", "Workbook last updated " + workbook_updated_on),
    el("small", "Workbook SHA-256 " + source_sha256),
  );
  if (announcement_url) {
    const link = el("a", "Timed BEA announcement");
    link.href = announcement_url;
    details.append(link);
  } else {
    details.append(el("small", "The workbook gives a date. BEACON uses the following midnight in New York."));
  }
  row.append(details);
  return row;
}

export function gdpHistory({ run, currentWorkspace, perform, download }) {
  let sequence = 0;
  let shown = pageSize;
  let view;

  function renderRows() {
    const releases = view?.releases ?? [];
    get("list").replaceChildren(...releases.slice(0, shown).map(estimate));
    get("more").hidden = releases.length <= shown;
    get("export").hidden = releases.length === 0;
    get("checksum").textContent = view?.input_sha256 ?? "";
  }

  async function inspect(id) {
    const current = ++sequence;
    const { state } = await readWorkspace(id);
    const result = await run({
      action: "inspect_bea", archive: state.bea ?? null, csv: false,
      quarter: get("quarter").value.trim() || null, cutoff: get("cutoff").value.trim() || null,
      clock: get("clock").value,
    });
    if (current !== sequence || id !== currentWorkspace()) return;
    view = result;
    shown = pageSize;
    get("summary").textContent = state.bea
      ? result.releases.length + " estimates · " + (result.clock === "local" ? "Workspace receipt" : "BEA publication")
        + " · Known by " + result.cutoff
      : "Load the official workbook to get started.";
    if (state.bea && !result.releases.length) {
      get("summary").textContent = "No estimates were available for that selection.";
    }
    renderRows();
  }

  async function accept(id, workbook) {
    const result = await updateWorkspace(id, async (state) => {
      const result = await run({ action: "accept_bea", archive: state.bea ?? null, workbook });
      if (!result.added) return null;
      state.bea = result.archive;
      return result;
    });
    if (id !== currentWorkspace()) return;
    await inspect(id);
    return result?.added ? result.added + " estimates added to the workspace."
      : "Workbook checked. Every estimate was already saved.";
  }

  get("query").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("gdp-status", "Checking the saved estimates…", () => inspect(currentWorkspace()), event.submitter);
  });

  get("refresh").addEventListener("click", ({ currentTarget }) => {
    const id = currentWorkspace();
    void perform("gdp-status", "Checking the published workbook copy…", async () => {
      const bytes = await providerBytes(new URL("./public-feeds/bea-gdp-gdi.json", import.meta.url), {
        accept: "application/json", limit: jsonLimit,
      });
      return accept(id, JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes)));
    }, currentTarget);
  });

  get("import").addEventListener("submit", (event) => {
    event.preventDefault();
    const id = currentWorkspace();
    void perform("gdp-status", "Checking the BEA workbook…", async () => {
      const file = get("file").files[0];
      const xlsx = file?.name.toLowerCase().endsWith(".xlsx");
      if (!file || file.size > (xlsx ? workbookLimit : jsonLimit)) {
        throw new Error("Choose a BEA workbook or verified copy within the size limit.");
      }
      const workbook = xlsx
        ? await run({ action: "parse_bea_workbook", workbook: new Uint8Array(await file.arrayBuffer()) })
        : JSON.parse(await file.text());
      return accept(id, workbook);
    }, event.submitter);
  });

  get("more").addEventListener("click", () => { shown += pageSize; renderRows(); });
  get("json").addEventListener("click", () => {
    if (view) download("beacon-bea-estimates.json", JSON.stringify(view, null, 2), "application/json");
  });
  get("csv").addEventListener("click", ({ currentTarget }) => {
    const selected = view;
    if (!selected) return;
    void perform("gdp-status", "Preparing the selected estimates…", async () => {
      const { state } = await readWorkspace(currentWorkspace());
      const result = await run({
        action: "inspect_bea", archive: state.bea, cutoff: selected.cutoff,
        quarter: selected.quarter, clock: selected.clock, csv: true,
      });
      if (result.input_sha256 !== selected.input_sha256) {
        throw new Error("The workspace changed. Show estimates again before exporting.");
      }
      download("beacon-bea-estimates.csv", result.csv, "text/csv");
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
      view = undefined;
      get("summary").textContent = "";
      get("status").textContent = "";
      get("status").classList.remove("error");
      get("query").reset();
      get("import").reset();
      renderRows();
    },
  };
}

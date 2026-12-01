import { providerBytes } from "./provider.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const limit = 2 * 1024 * 1024;
const pageSize = 30;
const get = (id) => document.getElementById("filings-" + id);
function text(tag, value) {
  const node = document.createElement(tag);
  if (value !== undefined) node.textContent = value;
  return node;
}

function link(label, url) {
  const node = text("a", label);
  node.href = url;
  return node;
}

export function filingHistory({ run, currentWorkspace, perform }) {
  const company = get("company");
  const picker = get("picker");
  const cutoff = get("cutoff");
  let view;
  let shown = pageSize;
  let operation = 0;

  function syncDownload() {
    const id = company.value.trim();
    const valid = /^\d{1,10}$/.test(id) && Number(id) > 0;
    const download = get("download");
    download.hidden = !valid;
    if (valid) download.href = "https://data.sec.gov/submissions/CIK" + id.padStart(10, "0") + ".json";
    else download.removeAttribute("href");
  }

  function renderRows() {
    const filings = view?.filings ?? [];
    get("list").replaceChildren(...filings.slice(0, shown).map(({ filing, receipt, index_url }) => {
      const item = text("li");
      const headline = filing.form + " filed " + filing.filed_on;
      const period = filing.period_end ? "Period ended " + filing.period_end + " · " : "";
      const details = text("details");
      details.append(
        text("summary", "Record details"),
        text("small", "Accession " + filing.accession),
        text("small", "EDGAR acceptance " + (filing.accepted_at ?? "unavailable")),
        text("small", "Imported file checksum " + receipt.response_sha256),
      );
      item.append(link(headline, index_url), text("small", period + "First received " + receipt.first_seen_at), details);
      return item;
    }));
    get("more").hidden = filings.length <= shown;
  }

  function render(result) {
    view = result;
    shown = pageSize;
    const selected = String(result.selected ?? "");
    picker.replaceChildren(new Option("Choose a saved company", ""), ...result.companies.map(({ cik, name }) =>
      new Option(name, String(cik), false, String(cik) === selected)));
    company.value = selected;
    syncDownload();
    get("summary").textContent = result.filings.length
      ? result.filings.length + " filings · Known by " + result.known_by
      : "No filings were available by this cutoff.";
    get("archive-list").replaceChildren(...result.older_files.map(({ block, url, saved }) => {
      const item = text("li");
      item.append(link(block.from + " to " + block.through, url),
        text("small", block.name + (saved ? " · Saved" : " · Available from EDGAR")));
      return item;
    }));
    get("archives").hidden = result.older_files.length === 0;
    renderRows();
  }

  async function inspect() {
    const current = ++operation;
    const id = currentWorkspace();
    const requested = picker.value || company.value.trim() || null;
    const { state } = await readWorkspace(id);
    const result = await run({
      action: "filings", history: state.filings ?? null, company: requested,
      cutoff: cutoff.value.trim() || null,
    });
    if (id === currentWorkspace() && current === operation) render(result);
  }

  function load(example, control) {
    const current = ++operation;
    const id = currentWorkspace();
    return perform("filings-status", "Checking the EDGAR file…", async () => {
      let payload;
      let olderFile = null;
      let expected = example ? "19617" : null;
      if (example) {
        payload = await providerBytes(new URL("./assets/jpm-filings-excerpt.json", import.meta.url), {
          accept: "application/json", limit,
        });
      } else {
        const file = get("file").files[0];
        if (!file || file.size > limit) throw new Error("Choose an EDGAR JSON file under 2 MiB.");
        if (get("kind").value === "older") {
          olderFile = file.name;
          expected = picker.value || company.value.trim();
          if (!expected) throw new Error("Choose the company for this older file.");
        }
        payload = new Uint8Array(await file.arrayBuffer());
      }
      const result = await updateWorkspace(id, async (state) => {
        const verified = await run({
          action: "import_filings", payload,
          options: { history: state.filings ?? null, company: expected, older_file: olderFile },
        });
        state.filings = verified.history;
        return verified;
      });
      if (id !== currentWorkspace() || current !== operation) return;
      cutoff.value = "";
      get("file").value = "";
      render(result.view);
      const count = result.imported.added_or_revised;
      return count === 1 ? "Saved one new or updated filing." : "Saved " + count + " new or updated filings.";
    }, control);
  }

  const open = () => perform("filings-status", "", inspect);
  company.addEventListener("input", () => {
    operation++;
    picker.value = "";
    syncDownload();
  });
  picker.addEventListener("change", () => {
    company.value = picker.value;
    syncDownload();
    void open();
  });
  get("form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("filings-status", "Reading saved filings…", inspect, event.submitter);
  });
  get("import-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void load(false, event.submitter);
  });
  get("example").addEventListener("click", (event) => void load(true, event.currentTarget));
  get("more").addEventListener("click", () => {
    shown += pageSize;
    renderRows();
  });
  return {
    open,
    clear() {
      operation++;
      view = undefined;
      cutoff.value = "";
      company.value = "";
      get("file").value = "";
      picker.length = 1;
      get("archive-list").replaceChildren();
      get("archives").hidden = true;
      get("summary").textContent = "";
      get("status").textContent = "";
      syncDownload();
      renderRows();
    },
  };
}

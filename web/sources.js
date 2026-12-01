import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (id) => document.getElementById("sources-" + id);
const fields = ["manifest", "observations", "exposures"];
const units = { percent: "%", usd_billions: "billion USD", percent_of_gdp: "% of GDP",
  percentage_points: "percentage points", index_1982_84: "index points" };
function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}
function button(label, action) {
  const control = text("button", label);
  control.type = "button";
  control.addEventListener("click", () => action(control));
  return control;
}

export function sourceCatalogue({ run, perform, currentWorkspace, useBIS, openFeed, importRemote }) {
  let official;
  let saved = [];
  let approvedWorkspace;
  const filter = get("filter");

  function render() {
    const query = filter.value.trim().toLowerCase();
    get("official").replaceChildren(...(official ?? [])
      .filter(({ contract, display_title }) => [display_title ?? contract.title, contract.provider, contract.series_key, contract.cadence]
        .some((value) => value.toLowerCase().includes(query)))
      .map(({ contract, display_title, direct, snapshot }) => {
        const row = document.createElement("li");
        const route = direct ? "Official API" : snapshot ? "Verified public copy" : "Saved history";
        const summary = text("p", contract.provider + " · " + contract.cadence + " · " + (units[contract.unit] ?? contract.unit));
        const link = text("a", "Source details");
        link.href = contract.source_url;
        const controls = document.createElement("div");
        controls.className = "source-controls";
        controls.append(link, button("Open series", () => openFeed(contract.id)));
        const info = document.createElement("div");
        const name = text("h3", display_title ?? contract.title);
        info.append(name, summary, text("small", route));
        row.append(info, controls);
        return row;
      }));
    get("no-matches").hidden = !!get("official").childElementCount;

    get("custom").replaceChildren(...saved.map((item) => {
      const row = document.createElement("li");
      const labels = document.createElement("div");
      labels.append(text("h3", item.name), text("small", new URL(item.urls[0]).host));
      const controls = document.createElement("div");
      controls.className = "source-controls";
      controls.append(button("Fetch and check", (control) => {
        const workspace = currentWorkspace();
        if (workspace !== approvedWorkspace) return;
        void perform("sources-custom-status", "Fetching the saved data files…", async () => {
          return importRemote(workspace, item.urls);
        }, control);
      }), button("Remove source", (control) => {
        const workspace = currentWorkspace();
        void perform("sources-custom-status", "", async () => {
          if (workspace !== approvedWorkspace) return;
          await updateWorkspace(workspace, (_, record) => {
            record.sources = (record.sources ?? []).filter((existing) => existing.name !== item.name);
          });
          await load(workspace);
          return "Removed the saved source.";
        }, control);
      }));
      row.append(labels, controls);
      return row;
    }));
  }

  async function load(workspace) {
    const [{ sources }, feeds] = await Promise.all([
      readWorkspace(workspace), official ?? run({ action: "monitor", operation: "list" }),
    ]);
    official = feeds;
    if (workspace !== currentWorkspace()) return;
    approvedWorkspace = workspace;
    saved = sources ?? [];
    render();
  }

  filter.addEventListener("input", render);
  get("use-bis").addEventListener("click", ({ target }) => {
    const workspace = currentWorkspace();
    void perform("sources-bis-status", "Opening the checked BIS data…", () => useBIS(workspace), target);
  });
  get("add").addEventListener("submit", (event) => {
    event.preventDefault();
    const workspace = currentWorkspace();
    void perform("sources-custom-status", "Saving the source…", async () => {
      const name = get("name").value.trim();
      if (!name || name.length > 100) throw new Error("Give this source a brief name.");
      const urls = fields.map((field) => {
        const url = new URL(get(field).value.trim());
        if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash || url.href.length > 2048) {
          throw new Error("Use HTTPS file addresses without keys or query text. The one-time import accepts query URLs.");
        }
        return url.href;
      });
      await updateWorkspace(workspace, (_, record) => {
        const items = record.sources ??= [];
        const index = items.findIndex((source) => source.name === name);
        if (index >= 0) items[index] = { name, urls };
        else {
          if (items.length >= 100) throw new Error("Keep up to 100 saved sources per workspace.");
          items.push({ name, urls });
        }
      });
      if (workspace === currentWorkspace()) {
        get("add").reset();
        await load(workspace);
      }
      return "Saved “" + name + "” in this browser workspace.";
    }, event.submitter);
  });
  return {
    open: () => perform("sources-catalogue-status", "Reading the source catalogue…", () => load(currentWorkspace())),
  };
}

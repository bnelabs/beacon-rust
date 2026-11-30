import { providerBytes } from "./provider.js";
import { table } from "./table.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (name) => document.getElementById("fed-" + name);
const dollars = new Intl.NumberFormat("en-US");
const changes = new Intl.NumberFormat("en-US", { signDisplay: "exceptZero" });
const maxHtml = 2 * 1024 * 1024;
const maxArchive = 1024 * 1024;
const today = () => new Date().toISOString().slice(0, 10);

function item(tag, text) {
  const node = document.createElement(tag);
  node.textContent = text;
  return node;
}

export function fedBorrowing({ run, download, currentWorkspace }) {
  const cutoff = get("cutoff");
  const clock = get("clock");
  const status = get("status");
  const summary = get("summary");
  const sample = get("sample");
  const historical = get("historical");
  const files = get("files");
  let archive;
  let task;
  let revision = 0;
  let reading = 0;

  function announce(message, error = false) {
    status.textContent = message;
    status.classList.toggle("error", error);
  }

  function marchRelease() {
    return archive?.releases.find(({ released_on }) => released_on === "2023-03-16")?.published_at;
  }

  async function inspect() {
    if (!archive) return;
    const request = ++reading;
    try {
      const view = await run({ action: "inspect_fed_borrowing", archive, cutoff: cutoff.value, clock: clock.value });
      if (request !== reading) return;
      const latest = view.releases[0];
      if (!latest) {
        summary.replaceChildren(item("p", "No releases in this archive were available by that time."));
      } else {
        const source = item("a", "View the original release");
        source.href = latest.source_url;
        summary.replaceChildren(
          item("strong", "USD " + dollars.format(latest.usd_millions) + " million"),
          item("p", "Balance on Wednesday, " + latest.observed_on),
        );
        if (view.weekly_change_usd_millions !== null) {
          summary.append(item("p", "Change from the prior Wednesday · " + changes.format(view.weekly_change_usd_millions) + " million US dollars"));
        }
        summary.append(item("p", latest.published_at ? "Published " + latest.published_at
          : "Release dated " + latest.released_on + ". "
            + (latest.clock_note ? "The printed release clock is uncertain. " : "The release gives a date only. ")
            + "Counted as public by " + latest.public_by + "."), source);
      }
      const checksum = item("p", "Archive SHA-256 " + view.input_sha256);
      checksum.className = "quiet liquidity-hash";
      get("rows").replaceChildren(checksum, table("Releases available by the selected time",
        ["Wednesday", "USD millions", "Public by (UTC)", "Received at (UTC)", "Source SHA-256"],
        view.releases.map((release) => [release.observed_on, dollars.format(release.usd_millions),
          release.public_by, release.retrieved_at, release.source_sha256])));
      get("details").hidden = !latest;
    } catch (error) {
      if (request !== reading) return;
      summary.replaceChildren(item("p", error.message));
      get("details").hidden = true;
    }
  }

  async function show(next, preferredCutoff) {
    archive = next;
    cutoff.value = preferredCutoff ?? today();
    clock.value = "public";
    get("result").hidden = false;
    get("jump").hidden = !marchRelease();
    await inspect();
  }

  async function add(readEntries, addMarch = false) {
    if (task) return;
    const workspace = currentWorkspace();
    const current = ++revision;
    task = current;
    files.disabled = sample.disabled = historical.disabled = true;
    announce("Checking release dates and source data…");
    try {
      const entries = await readEntries();
      const saved = await updateWorkspace(workspace, async (_state, record) => {
        let next = record.fed_borrowing ?? null;
        for (const entry of entries) {
          const payload = new Uint8Array(await entry.arrayBuffer());
          next = await run({ action: "import_fed_borrowing", archive: next, isArchive: entry.isArchive, payload });
        }
        record.fed_borrowing = next;
        return next;
      });
      if (current !== task || workspace !== currentWorkspace()) return;
      const event = addMarch && saved.releases.find(({ released_on }) => released_on === "2023-03-16");
      await show(saved, event?.published_at ?? undefined);
      if (current === task) announce(saved.releases.length + " releases checked and saved in this workspace.");
    } catch (error) {
      if (current === task) announce(error.message, true);
    } finally {
      if (current === task) {
        files.disabled = sample.disabled = historical.disabled = false;
        task = undefined;
      }
    }
  }

  function addBundled(file, addMarch) {
    return add(async () => {
      const bytes = await providerBytes(new URL("./assets/" + file, import.meta.url), { limit: maxArchive });
      return [{ isArchive: true, arrayBuffer: () => bytes.buffer }];
    }, addMarch);
  }
  sample.addEventListener("click", () => void addBundled("fed-march-2023.json", true));
  historical.addEventListener("click", () => void addBundled("fed-2018-2026.json", false));
  files.addEventListener("change", () => {
    const selected = Array.from(files.files);
    files.value = "";
    if (!selected.length) return;
    void add(() => {
      if (selected.length > 12) throw new Error("Choose up to 12 release files at a time.");
      return selected.map((file) => {
        const isArchive = /\.json$/i.test(file.name);
        if (!isArchive && !/\.html?$/i.test(file.name)) throw new Error("Choose dated Fed HTML or archive JSON files.");
        if (file.size > (isArchive ? maxArchive : maxHtml)) throw new Error("Fed HTML files can hold up to 2 MiB and archive JSON files up to 1 MiB.");
        return { isArchive, arrayBuffer: () => file.arrayBuffer() };
      });
    });
  });
  cutoff.addEventListener("change", () => void inspect());
  clock.addEventListener("change", () => void inspect());
  for (const [button, offset] of [["before", -1000], ["at", 0]]) {
    get(button).addEventListener("click", () => {
      const instant = marchRelease();
      if (!instant) return;
      clock.value = "public";
      cutoff.value = new Date(Date.parse(instant) + offset).toISOString().replace(".000Z", "Z");
      void inspect();
    });
  }
  get("save").addEventListener("click", () => {
    if (archive) download("beacon-fed-borrowing.json", JSON.stringify(archive), "application/json");
  });

  return {
    async open() {
      if (archive || task) return;
      const workspace = currentWorkspace();
      const opening = ++revision;
      try {
        const { fed_borrowing } = await readWorkspace(workspace);
        if (fed_borrowing && opening === revision) await show(fed_borrowing);
      } catch (error) {
        if (opening === revision) announce(error.message, true);
      }
    },
    clear() {
      revision++;
      reading++;
      task = archive = undefined;
      sample.disabled = historical.disabled = files.disabled = false;
      get("result").hidden = true;
      announce("");
    },
  };
}

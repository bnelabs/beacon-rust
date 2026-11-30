import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (id) => document.getElementById(id);
const keyFor = {
  legacy: (entry) => entry.snapshot.snapshot_id,
  legacy_exposures: (entry) => [entry.manifest.source_institution, entry.manifest.uploaded_at],
  legacy_jobs: (entry) => entry.archive_id,
};

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

export function legacyArchives({ run, currentWorkspace, perform, download }) {
  const list = get("archive-list");

  function section(label, evidence) {
    const details = document.createElement("details");
    details.append(text("summary", label), text("code", evidence));
    return details;
  }

  function snapshotDetails(snapshot) {
    const details = section("Snapshot · " + snapshot.snapshot.snapshot_id, snapshot.import_sha256);
    details.append(text("p", snapshot.tables.length + " source tables · captured " + snapshot.captured_at));
    const label = text("label", "Known by (UTC)");
    const date = document.createElement("input");
    date.type = "text";
    date.value = snapshot.captured_at;
    label.append(date);
    const control = text("button", "Inspect snapshot");
    control.type = "button";
    const result = text("pre", "");
    control.addEventListener("click", () => perform("archive-status", "Reading the archived vintage…", async () => {
      const view = await run({ action: "inspect_legacy", snapshot, cutoff: date.value });
      result.textContent = JSON.stringify(view, null, 2);
    }, control));
    details.append(label, control, result);
    return details;
  }

  function archivedJob(entry) {
    const details = section("Archived job · " + entry.job.id + " · " + entry.job.status, entry.import_sha256);
    const attachments = document.createElement("div");
    attachments.className = "actions";
    for (const file of entry.artifacts) {
      const control = text("button", "Save " + file.spec.filename);
      control.type = "button";
      control.addEventListener("click", () => {
        const contents = Uint8Array.from(atob(file.bytes), (character) => character.charCodeAt(0));
        download(file.spec.filename, contents, "application/octet-stream");
      });
      attachments.append(control);
    }
    details.append(attachments, text("pre", JSON.stringify(entry.job, null, 2)));
    return details;
  }

  async function show(workspaceId) {
    const { state } = await readWorkspace(workspaceId);
    if (currentWorkspace() !== workspaceId) return;
    const snapshots = (state.legacy ?? []).map(snapshotDetails);
    const exposures = (state.legacy_exposures ?? []).map((entry) => {
      const details = section("Exposures · " + entry.manifest.source_institution, entry.import_sha256);
      details.append(text("p", entry.liabilities.length + " directed claims · received " + entry.manifest.uploaded_at));
      details.append(text("pre", JSON.stringify(entry, null, 2)));
      return details;
    });
    const jobs = (state.legacy_jobs ?? []).map(archivedJob);
    list.replaceChildren(...snapshots, ...exposures, ...jobs);
  }

  get("archive-form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("archive-status", "Checking the selected archive files…", async () => {
      const workspaceId = currentWorkspace();
      const manifest = get("archive-manifest").files[0];
      const related = Array.from(get("archive-files").files);
      if (manifest.size > 1024 * 1024) throw new Error("Choose export settings smaller than 1 MiB.");
      if (related.reduce((sum, file) => sum + file.size, 0) > 64 * 1024 * 1024) {
        throw new Error("Choose up to 64 MiB of related files at a time.");
      }
      const files = [];
      for (const file of related) files.push([file.name, new Uint8Array(await file.arrayBuffer())]);
      const { slot, entry, key } = await run({
        action: "import_archive", kind: get("archive-kind").value, manifest: await manifest.text(), files,
      }, files.map(([, bytes]) => bytes.buffer));
      const message = await updateWorkspace(workspaceId, (state) => {
        const group = state[slot] ??= [];
        const previous = group.find((existing) => JSON.stringify(keyFor[slot](existing)) === JSON.stringify(key));
        if (previous?.import_sha256 === entry.import_sha256) return "This verified archive is already saved.";
        if (previous) throw new Error("The saved archive has different evidence. Open a separate workspace for this version.");
        group.push(entry);
        return "Archive verified and saved.";
      });
      await show(workspaceId);
      return message;
    }, event.submitter);
  });

  return { open: () => perform("archive-status", "", () => show(currentWorkspace())) };
}

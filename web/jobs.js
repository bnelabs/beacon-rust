import { connectEngine } from "./client.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const jobs = (state) => state.clearing_jobs ??= [];
const entries = (state) => jobs(state).map(({ entry }) => entry);
const find = (state, id) => jobs(state).find(({ entry }) => entry.id === id);
const retryable = new Set(["interrupted", "failed", "canceled"]);

const queueRequest = (operation, input) => ({ action: "queue", operation, ...input });

export function jobQueue({ run, currentWorkspace, perform, status, showResult }) {
  const list = document.getElementById("queue-list");
  const control = document.getElementById("queue-work");
  const call = (operation, input) => run(queueRequest(operation, input));
  let active;
  const cancellations = typeof BroadcastChannel === "function" ? new BroadcastChannel("beacon-job-cancellation") : null;
  function stop(workspaceId, id) {
    if (active?.workspaceId === workspaceId && active.id === id) active.engine.close();
  }
  cancellations?.addEventListener("message", ({ data }) => {
    if (data) stop(data.workspaceId, data.id);
  });

  function button(label, click) {
    const item = document.createElement("button");
    item.textContent = label;
    item.addEventListener("click", () => perform("queue-status", "Checking the selected job…", click, item));
    return item;
  }

  function updateJob(state, updated) {
    const items = jobs(state);
    const index = items.findIndex(({ entry }) => entry.id === updated.entry.id);
    if (index === -1) items.push(updated);
    else items[index] = updated;
  }

  async function add(workspaceId, operation, input) {
    return updateWorkspace(workspaceId, async (state) => {
      const args = operation === "retry" ? { original: find(state, input) } : input;
      const outcome = await call(operation, { entries: entries(state), ...args });
      if (outcome.job) updateJob(state, outcome.job);
      return outcome.existing ?? outcome.job.entry.id;
    });
  }

  async function open() {
    const workspaceId = currentWorkspace();
    try {
      await navigator.locks?.request("beacon-clearing:" + workspaceId, { ifAvailable: true }, async (lock) => {
        if (lock) await recover(workspaceId);
      });
      await showJobs(workspaceId);
    } catch (error) {
      if (currentWorkspace() === workspaceId) status("queue-status", error.message, true);
    }
  }

  async function showJobs(workspaceId) {
    const { state } = await readWorkspace(workspaceId);
    if (currentWorkspace() !== workspaceId) return;
    list.replaceChildren();
    if (!jobs(state).length) {
      list.textContent = "This workspace has no saved jobs.";
      return;
    }
    for (const { entry } of jobs(state).slice().reverse()) {
      const row = document.createElement("article");
      row.className = "job-row";
      const name = document.createElement("h3");
      name.textContent = "Job " + entry.id + " · " + entry.dataset_title;
      const detail = document.createElement("p");
      const jobStatus = entry.state.status;
      detail.textContent = jobStatus[0].toUpperCase() + jobStatus.slice(1)
        + (entry.cutoff ? " · data known by " + entry.cutoff : " · saved scenario inputs");
      row.append(name, detail);
      const actions = document.createElement("div");
      actions.className = "actions";
      if (jobStatus === "queued" || jobStatus === "running") {
        actions.append(button("Cancel job", async () => {
          await updateWorkspace(workspaceId, async (current) => {
            const canceled = await call("cancel", { job: find(current, entry.id) });
            updateJob(current, canceled);
            return canceled.entry.id;
          });
          stop(workspaceId, entry.id);
          cancellations?.postMessage({ workspaceId, id: entry.id });
          await showJobs(workspaceId);
          return "Job canceled.";
        }));
      }
      if (retryable.has(jobStatus)) {
        actions.append(button("Retry job", async () => {
          const id = await add(workspaceId, "retry", entry.id);
          await showJobs(workspaceId);
          return "Job " + id + " queued with the same inputs.";
        }));
      }
      if (jobStatus === "completed") {
        actions.append(button("View result", async () => {
          const { state: current } = await readWorkspace(workspaceId);
          const result = await call("result", { job: find(current, entry.id) });
          if (currentWorkspace() === workspaceId) await showResult(result, workspaceId);
        }));
      }
      if (entry.state.message) row.append(document.createTextNode(entry.state.message));
      row.append(actions);
      list.append(row);
    }
  }

  async function recover(workspaceId) {
    return updateWorkspace(workspaceId, async (state) => {
      let recovered = 0;
      for (const current of jobs(state)) {
        if (current.entry.state.status !== "running") continue;
        const interrupted = await call("interrupt", { job: current });
        if (interrupted) { updateJob(state, interrupted); recovered++; }
      }
      return recovered || null;
    });
  }

  async function process(workspaceId) {
    if (!navigator.locks) throw new Error("This browser cannot coordinate jobs across tabs. Open the inputs directly in Import data or Scenarios.");
    return navigator.locks.request("beacon-clearing:" + workspaceId, { ifAvailable: true }, async (lock) => {
      if (!lock) throw new Error("This workspace already has a running job worker.");
      await recover(workspaceId);
      let completed = 0;
      for (;;) {
        const job = await updateWorkspace(workspaceId, async (state) => {
          const queued = jobs(state).find(({ entry }) => entry.state.status === "queued");
          if (!queued) return null;
          const started = await call("start", { job: queued });
          updateJob(state, started);
          return started;
        });
        if (!job) break;
        const engine = connectEngine();
        const { id, state: jobState } = job.entry;
        active = { id, workspaceId, engine };
        let result = null;
        let failure = null;
        try {
          await showJobs(workspaceId);
          const { state } = await readWorkspace(workspaceId);
          const saved = find(state, id)?.entry.state;
          if (saved?.status !== "running" || saved.started_at !== jobState.started_at) continue;
          result = await engine.run(queueRequest("calculate", { request: job.request }));
        } catch (error) { failure = error.message; }
        finally { engine.close(); active = undefined; }
        const saved = await updateWorkspace(workspaceId, async (state) => {
          const finished = await call("finish", { job: find(state, id), started: jobState.started_at, result, failure });
          if (finished) updateJob(state, finished);
          return finished;
        });
        if (saved?.entry.state.status === "completed") completed++;
      }
      await showJobs(workspaceId);
      return completed === 1 ? "1 job completed." : completed + " jobs completed.";
    });
  }

  control.addEventListener("click", () => perform("queue-status", "Processing the workspace queue…", () => process(currentWorkspace()), control));
  document.getElementById("queue-refresh").addEventListener("click", open);
  return {
    add: (workspaceId, input) => add(workspaceId, "add", input),
    addScenario: (workspaceId, input) => add(workspaceId, "add_scenario", { case: input }),
    open,
  };
}

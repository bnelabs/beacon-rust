const NAME = "beacon-rust-web";
const STORE = "workspaces";

let opened;
function database() {
  if (!opened) {
    opened = new Promise((resolve, reject) => {
      const request = indexedDB.open(NAME, 1);
      request.onupgradeneeded = () => {
        request.result.createObjectStore(STORE, { keyPath: "id" });
      };
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  }
  return opened;
}

function emptyWorkspace() {
  return { id: "default", title: "Browser workspace", revision: 0, state: { datasets: [], monitoring: [] } };
}

export async function workspaces() {
  const db = await database();
  const saved = await new Promise((resolve, reject) => {
    const request = db.transaction(STORE).objectStore(STORE).getAll();
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  if (!saved.some(({ id }) => id === "default")) saved.unshift(emptyWorkspace());
  return saved;
}

export async function readWorkspace(id) {
  const db = await database();
  const saved = await new Promise((resolve, reject) => {
    const request = db.transaction(STORE).objectStore(STORE).get(id);
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });
  if (!saved && id === "default") return emptyWorkspace();
  if (!saved) throw new Error("That browser workspace could not be opened.");
  return saved;
}

export async function saveWorkspace(workspace) {
  const db = await database();
  return new Promise((resolve, reject) => {
    const transaction = db.transaction(STORE, "readwrite");
    const store = transaction.objectStore(STORE);
    const read = store.get(workspace.id);
    let stale = false;
    read.onsuccess = () => {
      if ((read.result?.revision ?? 0) !== workspace.revision) {
        stale = true;
        transaction.abort();
        return;
      }
      store.put({ ...workspace, revision: workspace.revision + 1 });
    };
    transaction.oncomplete = () => resolve();
    transaction.onabort = () => reject(stale
      ? new WorkspaceChanged("This workspace changed in another tab. Try the operation again.")
      : (transaction.error ?? new Error("Could not save the workspace.")));
  });
}

class WorkspaceChanged extends Error {}

export async function updateWorkspace(id, update) {
  for (let attempt = 0; attempt < 3; attempt++) {
    const workspace = await readWorkspace(id);
    const result = await update(workspace.state, workspace);
    if (result === null) return null;
    try {
      await saveWorkspace(workspace);
      return result;
    } catch (error) {
      if (!(error instanceof WorkspaceChanged) || attempt === 2) throw error;
    }
  }
}

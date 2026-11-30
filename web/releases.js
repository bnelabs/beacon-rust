import { providerBytes } from "./provider.js";
import { readWorkspace, updateWorkspace } from "./workspace.js";

const get = (id) => document.getElementById("releases-" + id);
function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

export function releaseHistory({ run, currentWorkspace, perform }) {
  const cutoff = get("cutoff");

  async function inspect(workspaceId) {
    const { state } = await readWorkspace(workspaceId);
    const view = await run({ action: "releases", history: state.news, cutoff: cutoff.value.trim() || null });
    if (workspaceId !== currentWorkspace()) return;
    get("receipt").textContent = "Known by " + view.known_by + " · last local check "
      + (view.latest_refresh_at ?? "unavailable") + ".";
    const rows = view.releases.map(({ headline, first_seen_at }) => {
      const row = text("li");
      const link = text("a", headline.title);
      link.href = headline.url;
      row.append(link, text("small", "Published " + headline.published_at + " · first seen " + first_seen_at));
      return row;
    });
    get("empty").hidden = rows.length > 0;
    get("list").replaceChildren(...rows);
  }

  async function refresh(published, control) {
    const workspaceId = currentWorkspace();
    return perform("releases-status", "Checking the official releases…", async () => {
      let payload;
      if (published) {
        payload = await providerBytes(new URL("./public-feeds/fed-monetary-policy.json", import.meta.url), {
          accept: "application/json", limit: 1024 * 1024,
        });
      } else {
        const file = get("file").files[0];
        if (!file || file.size > 512 * 1024) throw new Error("Choose an RSS file under 512 KiB.");
        payload = new Uint8Array(await file.arrayBuffer());
      }
      const outcome = await updateWorkspace(workspaceId, async (state) => {
        const verified = await run({ action: "finish_releases", history: state.news ?? null, payload, published });
        state.news = verified.history;
        return verified;
      });
      if (workspaceId !== currentWorkspace()) return;
      await inspect(workspaceId);
      return outcome.added + " new or revised releases saved."
        + (outcome.hosted_retrieved_at ? " Published feed copy retrieved " + outcome.hosted_retrieved_at + "." : "");
    }, control);
  }

  get("form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("releases-status", "Checking the release history…", () => inspect(currentWorkspace()), event.submitter);
  });
  get("refresh").addEventListener("click", (event) => refresh(true, event.currentTarget));
  get("import").addEventListener("click", (event) => refresh(false, event.currentTarget));
  return {
    open: () => perform("releases-status", "", () => inspect(currentWorkspace())),
    clear() {
      cutoff.value = "";
      get("list").replaceChildren();
      get("receipt").textContent = "";
      get("empty").hidden = false;
    },
  };
}

import { responseBytes } from "./provider.js";

const get = (id) => document.getElementById("companion-" + id);
const example = "Run the March 2023 study with outside cash in France set to zero.";

function loopbackOrigin(value) {
  const port = /^http:\/\/127\.0\.0\.1:(\d{1,5})\/?$/.exec(value.trim())?.[1];
  if (!port || Number(port) < 1 || Number(port) > 65535) {
    throw new Error("Enter the local address printed by the companion.");
  }
  return "http://127.0.0.1:" + Number(port);
}

async function request(session, path, task) {
  const controller = new AbortController();
  const isRun = typeof task === "string";
  const timeout = setTimeout(() => controller.abort(), isRun ? 92_000 : 20_000);
  try {
    const response = await fetch(session.origin + path, {
      method: isRun ? "POST" : "GET",
      mode: "cors",
      credentials: "omit",
      cache: "no-store",
      referrerPolicy: "no-referrer",
      redirect: "error",
      targetAddressSpace: "loopback",
      headers: {
        Authorization: "Bearer " + session.code,
        ...(isRun ? { "Content-Type": "application/json" } : {}),
      },
      body: isRun ? JSON.stringify({ task }) : undefined,
      signal: controller.signal,
    });
    const bytes = await responseBytes(response, 256 * 1024);
    const payload = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
    if (!response.ok) throw new Error(typeof payload?.error === "string" ? payload.error : "The companion rejected the request.");
    return payload;
  } catch (error) {
    if (error.name === "AbortError") throw new Error("The companion took too long to respond. Check the Terminal window.");
    if (error.name === "TypeError") {
      throw new Error("Could not reach the companion. Keep it running on this Mac and allow local access in Chrome's site settings.");
    }
    if (error.name === "SyntaxError") throw new Error("The local address returned an unexpected response.");
    throw error;
  } finally {
    clearTimeout(timeout);
  }
}

export function companionPanel({ perform, download }) {
  const address = get("address");
  const code = get("code");
  const task = get("task");
  let current;
  let result;

  function clearResult() {
    result = undefined;
    get("result").hidden = true;
    get("answer").textContent = "";
    get("output").textContent = "";
    get("receipts").open = false;
    get("run-status").textContent = "";
  }

  function disconnect() {
    current = undefined;
    code.value = "";
    task.value = "";
    get("connection").hidden = false;
    get("task-form").hidden = true;
    get("status").textContent = "";
    clearResult();
  }

  get("disconnect").addEventListener("click", disconnect);
  window.addEventListener("pagehide", disconnect);
  address.addEventListener("input", () => { code.value = ""; });
  get("example").addEventListener("click", () => { task.value = example; task.focus(); });

  get("connection").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("companion-status", "Connecting to this Mac…", async () => {
      const enteredAddress = address.value;
      const enteredCode = code.value;
      const session = { origin: loopbackOrigin(enteredAddress), code: enteredCode.trim() };
      if (!/^[0-9a-f]{64}$/.test(session.code)) throw new Error("Enter the connection code printed by the companion.");
      let permission;
      try { permission = await navigator.permissions?.query({ name: "loopback-network" }); } catch { /* Older browsers prompt on connect. */ }
      if (permission?.state === "denied") {
        throw new Error("Allow loopback access in Chrome's site settings, then connect again.");
      }
      const scope = await request(session, "/status");
      if (scope?.version !== 1 || scope.assistant !== "Codex" || !Array.isArray(scope.tools)) {
        throw new Error("Use the browser companion from a current BEACON app.");
      }
      if (address.value !== enteredAddress || code.value !== enteredCode) return;
      code.value = "";
      current = session;
      get("connection").hidden = true;
      get("task-form").hidden = false;
      task.focus();
      const access = [];
      if (scope.workspace) access.push("your selected workspace");
      if (scope.fitting_files) access.push("your selected fitting files");
      if (scope.scenario_case) access.push("your selected scenario case");
      return "Codex connected. It can use " + ["the built-in data", ...access].join(" and ") + ".";
    }, event.submitter);
  });

  get("task-form").addEventListener("submit", (event) => {
    event.preventDefault();
    if (!current) return;
    clearResult();
    const session = current;
    void perform("companion-run-status", "Codex is working…", async () => {
      const message = task.value.trim();
      if (!message || new TextEncoder().encode(message).length > 4096) throw new Error("Enter a shorter task.");
      const output = await request(session, "/run", message);
      if (current !== session) return;
      if (typeof output?.answer !== "string" || !Array.isArray(output.calls)) throw new Error("The companion returned an unexpected result.");
      result = output;
      get("answer").textContent = output.answer;
      get("output").textContent = JSON.stringify(output.calls, null, 2);
      get("receipts").hidden = output.calls.length === 0;
      get("result").hidden = false;
      if (output.limited) return "Codex finished. Some tool details exceeded the reply limit.";
      return output.calls.some((call) => call.completed) ? "Codex finished and returned BEACON tool results." : "Codex returned an answer without a completed BEACON calculation.";
    }, event.submitter);
  });

  get("download").addEventListener("click", () => {
    if (result) download("beacon-codex-result.json", JSON.stringify(result, null, 2), "application/json");
  });
}

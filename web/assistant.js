import { calculate, scenarioMethods, toolJson } from "./calculation-tools.js";
import { readWorkspace } from "./workspace.js";
import { fundingInputs } from "./liquidity.js";

const bases = {
  openai: "https://api.openai.com/v1/",
  anthropic: "https://api.anthropic.com/v1/",
  gemini: "https://generativelanguage.googleapis.com/v1beta/openai/",
  hf: "https://router.huggingface.co/v1/",
};
const scenarios = scenarioMethods.filter((method) => method !== "price_fit");
const modelId = /^[A-Za-z0-9_.:/-]{1,256}$/;
const routeId = /^[a-z0-9-]{1,64}$/;

function contract(name, description, properties = {}, required = []) {
  return {
    type: "function",
    function: { name, description, parameters: { type: "object", properties, required, additionalProperties: false } },
  };
}
const publicTools = [
  contract("run_march_2023_study", "Run the public BIS banking study. Set funding_freeze to model the loss of France's assumed outside cash.",
    { funding_freeze: { type: "boolean" } }, ["funding_freeze"]),
  contract("read_model_cards", "Read the available BEACON model cards."),
  contract("fit_public_funding", "Collect and fit the official history for selected markets. Return scores, input units and checksums.",
    fundingInputs.properties, fundingInputs.required),
  contract("fit_sample_price_impact", "Fit the bundled sale history and compare later errors with two baselines."),
  contract("run_sample_scenario", "Run one of BEACON's bundled risk scenarios.",
    { kind: { type: "string", enum: scenarios } }, ["kind"]),
];
const workspaceFields = { dataset: { type: "string" }, known_by: { type: "string" } };
const fileTool = contract("run_attached_calculation", "Calculate the selected method with the attached input file. The tool returns a summary and its checksum.");
const stressInput = { ...workspaceFields, institution: { type: "string" }, starting_cash: { type: "number" } };
const workspaceTools = [
  contract("list_workspace_datasets", "List dataset IDs and titles in the workspace allowed for this task."),
  contract("inspect_workspace_cutoff", "Check the receipt cutoff for an allowed dataset.", workspaceFields, ["dataset", "known_by"]),
  contract("run_workspace_clearing", "Calculate clearing from an allowed dataset at an exact UTC date or timestamp. To override cash, provide both an institution ID and starting_cash.", stressInput, ["dataset", "known_by"]),
];

function summary(report) {
  return {
    dataset: report.inputs.manifest.dataset_id,
    data_kind: report.inputs.manifest.data_kind,
    known_by: report.inputs.as_of,
    currency: report.inputs.manifest.network.unit,
    total_owed: report.result.total_nominal,
    total_paid: report.result.total_paid,
    unpaid: report.result.total_shortfall,
    institutions_with_shortfall: report.result.institutions.filter((row) => row.defaulted).length,
    converged: report.result.converged,
    residual: report.result.residual_max_abs,
    input_checksum: report.certificate.input_digest,
    result_checksum: report.scenario_digest,
  };
}

export function assistantConnections({ run, currentWorkspace, perform, showStudy, fitFunding }) {
  const get = (id) => document.getElementById("assistant-" + id);
  const provider = get("provider");
  const model = get("model");
  const route = get("route");
  const key = get("key");
  const output = get("result");
  const scope = get("scope");
  let models = [];

  function base() {
    const value = bases[provider.value] ?? get("endpoint").value.trim();
    let url;
    try { url = new URL(value); }
    catch { throw new Error("Choose a provider or enter its HTTPS API address."); }
    if (url.protocol !== "https:" || url.username || url.password || url.search || url.hash) {
      throw new Error("Use an HTTPS API address with no credentials or query in it.");
    }
    if (!url.pathname.endsWith("/")) url.pathname += "/";
    return url;
  }

  function showDestination() {
    try { get("destination").textContent = "Sends the task and tool summaries to " + base().host + "."; }
    catch { get("destination").textContent = ""; }
  }

  function selectRoutes() {
    const row = models.find(({ id }) => id === model.value);
    route.replaceChildren(new Option("Automatic", ""),
      ...(row?.routes ?? []).map(({ provider, context_length }) =>
        new Option(provider + (context_length ? " · " + context_length.toLocaleString() + " context tokens" : ""), provider)));
    get("route-label").hidden = !row?.routes?.length;
    if (provider.value === "hf" && row) {
      get("card").href = "https://huggingface.co/" + row.id.split("/").map(encodeURIComponent).join("/");
      get("card").hidden = false;
    } else {
      get("card").hidden = true;
    }
  }

  provider.addEventListener("change", () => {
    get("endpoint-label").hidden = provider.value !== "compatible";
    key.value = "";
    model.value = "";
    models = [];
    get("models").replaceChildren();
    output.hidden = true;
    selectRoutes();
    showDestination();
  });
  get("endpoint").addEventListener("change", () => { key.value = ""; showDestination(); });
  model.addEventListener("input", selectRoutes);
  get("example").addEventListener("click", () => {
    get("task").value = "Run the March 2023 study with and without the France funding freeze. Explain what changed and show the unpaid amounts.";
  });

  get("load").addEventListener("click", () => perform("assistant-status", "Reading the provider’s model list…", async () => {
    const selected = provider.value;
    const endpoint = new URL("models", base());
    const token = selected === "hf" ? "" : key.value.trim();
    if (!token && selected !== "hf" && selected !== "compatible") throw new Error("Enter the provider key to list its models.");
    const body = await request(endpoint, token, undefined, selected);
    if (!Array.isArray(body.data)) throw new Error("The provider returned an invalid model list.");
    if (provider.value !== selected || new URL("models", base()).href !== endpoint.href) return;
    models = body.data.filter((row) => typeof row.id === "string" && modelId.test(row.id))
      .map((row) => ({ id: row.id, routes: selected === "hf" && Array.isArray(row.providers) ? row.providers.filter((item) =>
        item.status === "live" && item.supports_tools === true && typeof item.provider === "string" && routeId.test(item.provider)) : [] }))
      .filter((row) => selected !== "hf" || row.routes.length > 0)
      .sort((left, right) => left.id.localeCompare(right.id)).slice(0, 250);
    get("models").replaceChildren(...models.map(({ id }) => new Option(id)));
    return models.length + (models.length === 1 ? " model" : " models") + " available. Start typing in Model name to choose one.";
  }, get("load")));

  async function attachment() {
    const file = get("calculation-file").files[0];
    if (!file) return null;
    const method = get("calculation-kind").value;
    if (file.size > 16 * 1024 * 1024) throw new Error("Choose an input file no larger than 16 MiB.");
    return { method, input: toolJson(await file.text(), "calculation file", 16 * 1024 * 1024) };
  }

  async function invoke(name, args, workspaceId, attached) {
    if (name === "run_march_2023_study") {
      if (typeof args.funding_freeze !== "boolean") throw new Error("Choose a true or false funding freeze.");
      return summary(await showStudy(args.funding_freeze));
    }
    if (name === "read_model_cards") return run({ action: "models" });
    if (name === "fit_public_funding") return fitFunding(args);
    if (name === "fit_sample_price_impact") return calculate(run, "price_fit");
    if (name === "run_sample_scenario") return calculate(run, args.kind);
    if (name === "run_attached_calculation" && attached) return calculate(run, attached.method, attached);
    if (!workspaceId) throw new Error("Workspace data is outside the scope of this task.");
    const { state } = await readWorkspace(workspaceId);
    if (name === "list_workspace_datasets") {
      return state.datasets.slice(0, 100).map(({ manifest }) => ({ id: manifest.dataset_id, title: manifest.title }));
    }
    const dataset = state.datasets.find((item) => item.manifest.dataset_id === args.dataset);
    if (!dataset) throw new Error("Choose an existing dataset from the allowed workspace.");
    if (typeof args.known_by !== "string") throw new Error("Provide an exact UTC cutoff.");
    switch (name) {
      case "inspect_workspace_cutoff": {
        const { inputs, certificate } = await run({ action: "inspect", dataset, cutoff: args.known_by });
        return { known_by: inputs.as_of, input_checksum: certificate.input_digest, observations: inputs.observations.length,
          missing: inputs.observations.filter((row) => row.data.value === null).length,
          network_available: Boolean(inputs.network), unit: inputs.manifest.network.unit };
      }
      case "run_workspace_clearing": {
        const hasOverride = args.institution !== undefined || args.starting_cash !== undefined;
        if (hasOverride && (typeof args.institution !== "string" || !Number.isFinite(args.starting_cash))) {
          throw new Error("A cash override needs both an institution ID and a finite amount.");
        }
        return summary(await run({ action: "clear", dataset, cutoff: args.known_by,
          starting_cash: hasOverride ? { institution: args.institution, amount: args.starting_cash } : null,
        }));
      }
      default:
        throw new Error("Choose an available BEACON tool.");
    }
  }

  get("form").addEventListener("submit", (event) => {
    event.preventDefault();
    void perform("assistant-status", "Waiting for the selected assistant…", async () => {
      const selected = provider.value;
      const endpoint = new URL(selected === "anthropic" ? "messages" : "chat/completions", base());
      const token = key.value.trim();
      if (!token && selected !== "compatible") throw new Error("Enter the provider key or token for this task.");
      const name = model.value.trim();
      if (!modelId.test(name)) throw new Error("Enter the exact name of a tool-capable model.");
      const routed = selected === "hf" && !get("route-label").hidden && route.value ? name + ":" + route.value : name;
      const task = get("task").value.trim();
      if (!task || new TextEncoder().encode(task).length > 8000) throw new Error("Enter a task of at most 8,000 bytes.");
      const workspaceId = scope.checked ? currentWorkspace() : undefined;
      scope.checked = false;
      const attached = await attachment();
      get("calculation-file").value = "";
      const tools = publicTools.concat(workspaceId ? workspaceTools : [], attached ? [fileTool] : []);
      const allowed = new Set(tools.map((item) => item.function.name));
      const progress = await complete(endpoint, token, selected, routed, task, tools, async (name, parameters) => {
        if (!allowed.has(name)) throw new Error("That tool is outside the scope of this task.");
        return invoke(name, parameters, workspaceId, attached);
      }, (count) => { get("status").textContent = "Completed " + count + " tool calls."; });
      if (!workspaceId || workspaceId === currentWorkspace()) render(progress);
    }, event.submitter);
  });

  function render({ answer, receipts }) {
    output.hidden = false;
    const title = document.createElement("h2");
    title.textContent = "Assistant result";
    const message = document.createElement("p");
    message.textContent = answer;
    output.replaceChildren(title, message);
    if (!receipts.length) {
      const notice = document.createElement("p");
      notice.className = "quiet";
      notice.textContent = "The provider returned a text answer without running a BEACON tool.";
      output.append(notice);
    }
    for (const { tool, result } of receipts) {
      const details = document.createElement("details");
      const name = document.createElement("summary");
      name.textContent = tool.replaceAll("_", " ");
      const value = document.createElement("pre");
      value.textContent = JSON.stringify(result, null, 2);
      details.append(name, value);
      output.append(details);
    }
  }

  return { clear() { scope.checked = false; get("calculation-file").value = ""; output.hidden = true; } };
}

async function complete(endpoint, token, provider, model, task, tools, invoke, progress) {
  const system = "Use BEACON tools for numerical work. Explain results in plain English with units and cutoff. State which inputs are reported and which are assumed. Describe only calculations verified by a tool.";
  const claude = provider === "anthropic";
  const messages = [{ role: "user", content: task }];
  if (!claude) messages.unshift({ role: "system", content: system });
  const receipts = [];
  const seen = new Set();
  for (let round = 0; round < 5; round++) {
    const body = claude ? {
      model, system, messages, max_tokens: 1400,
      tools: tools.map(({ function: tool }) => ({ name: tool.name, description: tool.description, input_schema: tool.parameters })),
    } : {
      model, messages, tools, tool_choice: "auto", stream: false,
      [provider === "openai" || provider === "gemini" ? "max_completion_tokens" : "max_tokens"]: 1400,
    };
    const response = await request(endpoint, token, body, provider);
    const answer = claude ? anthropicMessage(response) : response.choices?.[0]?.message;
    if (!answer) throw new Error("The provider returned no usable answer.");
    if (!Array.isArray(answer.tool_calls) || !answer.tool_calls.length) {
      if (typeof answer.content !== "string" || !answer.content.trim()) throw new Error("The provider returned no readable answer.");
      return { answer: answer.content.trim(), receipts };
    }
    if (receipts.length + answer.tool_calls.length > 8) throw new Error("This task exceeded its eight-tool limit.");
    const calls = answer.tool_calls.map((call) => {
      const fn = call.function;
      if (typeof call.id !== "string" || !modelId.test(call.id) || seen.has(call.id)
        || typeof fn?.name !== "string" || fn.name.length > 100
        || typeof fn.arguments !== "string" || fn.arguments.length > 8000) {
        throw new Error("The assistant returned an invalid or repeated tool call.");
      }
      seen.add(call.id);
      return { id: call.id, type: "function", function: { name: fn.name, arguments: fn.arguments } };
    });
    messages.push(claude ? { role: "assistant", content: response.content }
      : { role: "assistant", content: typeof answer.content === "string" ? answer.content : null, tool_calls: calls });
    const claudeResults = [];
    for (const call of calls) {
      let result;
      try {
        const args = JSON.parse(call.function.arguments);
        if (!args || typeof args !== "object" || Array.isArray(args)) throw new Error("Tool arguments must be an object.");
        result = await invoke(call.function.name, args);
      } catch (error) { result = { error: error.message }; }
      const content = JSON.stringify(result);
      const bounded = content.length <= 40_000 ? content
        : JSON.stringify({ error: "The result is too large to send to the provider. Inspect the local receipt." });
      if (claude) {
        claudeResults.push({ type: "tool_result", tool_use_id: call.id, content: bounded, is_error: !!result.error || bounded !== content });
      } else {
        messages.push({ role: "tool", tool_call_id: call.id, content: bounded });
      }
      receipts.push({ tool: call.function.name, result });
      progress(receipts.length);
    }
    if (claude) messages.push({ role: "user", content: claudeResults });
  }
  throw new Error("This task reached its five-request limit without a final answer.");
}

function anthropicMessage(response) {
  if (!Array.isArray(response.content)) return null;
  return {
    content: response.content.filter((part) => part.type === "text").map((part) => part.text).join("\n"),
    tool_calls: response.content.filter((part) => part.type === "tool_use")
      .map(({ id, name, input }) => ({ id, function: { name, arguments: JSON.stringify(input) } })),
  };
}

async function request(url, token, body, provider) {
  const controller = new AbortController();
  const timer = setTimeout(() => controller.abort(), 30_000);
  try {
    const headers = { Accept: "application/json" };
    if (provider === "anthropic") {
      headers["anthropic-version"] = "2023-06-01";
      headers["anthropic-dangerous-direct-browser-access"] = "true";
      headers["x-api-key"] = token;
    } else if (token) {
      headers.Authorization = "Bearer " + token;
    }
    if (body) headers["Content-Type"] = "application/json";
    const response = await fetch(url, { headers, method: body ? "POST" : "GET", body: body ? JSON.stringify(body) : undefined,
      credentials: "omit", redirect: "error", signal: controller.signal });
    if (!response.ok) throw new Error("The provider returned HTTP " + response.status + ".");
    if (!response.body) throw new Error("The provider returned an empty response.");
    const decoder = new TextDecoder();
    const parts = [];
    const reader = response.body.getReader();
    let length = 0;
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      length += value.length;
      if (length > 2 * 1024 * 1024) { await reader.cancel(); throw new Error("The provider response exceeds 2 MiB."); }
      parts.push(decoder.decode(value, { stream: true }));
    }
    parts.push(decoder.decode());
    return JSON.parse(parts.join(""));
  } catch (error) {
    if (error.name === "AbortError" || error.name === "TypeError") {
      throw new Error("The browser could not reach the selected provider. Check its HTTPS address and browser access.");
    }
    throw error;
  } finally { clearTimeout(timer); }
}

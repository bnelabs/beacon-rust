import { toolJson } from "./calculation-tools.js";
import { mcpClient } from "./mcp-client.js";

const get = (id) => document.getElementById("mcp-" + id);

export function remoteTools({ perform, download, saveDataset }) {
  const address = get("address");
  const token = get("token");
  const picks = get("tools");
  const args = get("arguments");
  let current;
  let output;

  function reset() {
    current = undefined;
    output = undefined;
    get("tool-form").hidden = true;
    get("result").hidden = true;
    get("import").hidden = true;
    get("disconnect").hidden = true;
    get("status").textContent = "";
    get("call-status").textContent = "";
  }

  address.addEventListener("input", () => { token.value = ""; reset(); });
  token.addEventListener("input", reset);
  get("disconnect").addEventListener("click", () => {
    token.value = "";
    args.value = "{}";
    reset();
  });

  function showTool() {
    const tool = current?.tools.find((item) => item.name === picks.value);
    get("call").disabled = !tool;
    get("description").textContent = typeof tool?.description === "string" ? tool.description.slice(0, 1000) : "";
    get("schema").textContent = tool ? JSON.stringify(tool.inputSchema, null, 2) : "";
    const required = tool?.inputSchema.required;
    get("required").textContent = Array.isArray(required) && required.length
      ? "Required fields " + required.join(", ") + "." : "No required fields.";
    args.value = "{}";
    get("result").hidden = true;
    get("import").hidden = true;
    output = undefined;
  }
  picks.addEventListener("change", showTool);
  get("connection").addEventListener("submit", (event) => {
    event.preventDefault();
    reset();
    const chosen = { address: address.value.trim(), token: token.value.trim() };
    void perform("mcp-status", "Connecting and reading the tool list…", async () => {
      if (chosen.token.length > 4096) throw new Error("The access token is too long.");
      const connection = mcpClient(chosen.address, chosen.token);
      const details = await connection.connect();
      if (address.value.trim() !== chosen.address || token.value.trim() !== chosen.token) return;
      current = { connection, tools: details.tools };
      get("disconnect").hidden = false;
      picks.replaceChildren(...current.tools.map((tool) =>
        new Option(typeof tool.title === "string" ? tool.title + " · " + tool.name : tool.name, tool.name)));
      get("tool-form").hidden = !current.tools.length;
      showTool();
      return details.server + " · " + current.tools.length + (current.tools.length === 1 ? " tool" : " tools")
        + " · MCP " + details.version + ".";
    }, event.submitter);
  });

  get("tool-form").addEventListener("submit", (event) => {
    event.preventDefault();
    const connected = current;
    const tool = connected?.tools.find((item) => item.name === picks.value);
    void perform("mcp-call-status", "Running the selected tool…", async () => {
      if (!tool) throw new Error("Choose a listed tool.");
      const input = toolJson(args.value, "tool input", 64 * 1024);
      const missing = (Array.isArray(tool.inputSchema.required) ? tool.inputSchema.required : [])
        .filter((key) => typeof key === "string" && !Object.hasOwn(input, key));
      if (missing.length) throw new Error("Add the required fields " + missing.join(", ") + ".");
      const result = await connected.connection.call(tool, input);
      if (current !== connected || picks.value !== tool.name) return;
      output = result;
      get("output").textContent = JSON.stringify(result, null, 2);
      get("result").hidden = false;
      get("import").hidden = !datasetFiles(result);
      return result?.isError ? "The tool reported an error. Open its response for details." : "The server returned a tool response.";
    }, event.submitter);
  });

  get("import").addEventListener("click", ({ target }) =>
    perform("mcp-call-status", "Checking the returned dataset…", async () => {
      const files = datasetFiles(output);
      if (!files) throw new Error("Run a tool that returns BEACON dataset files.");
      const encoder = new TextEncoder();
      return saveDataset(files.map((part) => encoder.encode(part)));
    }, target));

  get("download").addEventListener("click", () => {
    if (output !== undefined) download("beacon-connector-result.json", JSON.stringify(output, null, 2), "application/json");
  });
}

function datasetFiles(result) {
  if (result?.isError) return null;
  const data = result?.structuredContent?.beacon_dataset;
  const files = [data?.manifest_json, data?.observations_csv, data?.exposures_csv];
  return data?.schema_version === 1 && files.every((file) => typeof file === "string") ? files : null;
}

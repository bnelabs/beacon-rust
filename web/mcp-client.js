const modern = "2026-07-28";
const legacy = ["2025-11-25", "2025-06-18", "2025-03-26"];
const client = { name: "BEACON Rust browser", version: "0.4.0" };
const maxBytes = 1024 * 1024;
const headerName = /^[!#$%&'*+.^_`|~0-9A-Za-z-]{1,64}$/;
const toolName = /^[A-Za-z0-9._:/-]{1,128}$/;
const rpcErrors = new Set([-32020, -32021, -32022]);

class RpcError extends Error {
  constructor(status, code, supported) {
    super(code === -32022 ? "The server does not support a compatible MCP version."
      : code === -32020 ? "The tool's request headers no longer match its input settings. Reconnect to list its current tools."
        : status === 401 || status === 403 ? "The server refused this browser or access token."
          : code ? "The MCP server returned error " + code + "." : "The MCP server returned HTTP " + status + ".");
    this.status = status;
    this.code = code;
    this.supported = supported;
  }
}

function headerValue(value) {
  const text = String(value);
  if (/^[\x20-\x7e\t]*$/.test(text) && text.trim() === text && !/^=\?base64\?.*\?=$/.test(text)) return text;
  const bytes = new TextEncoder().encode(text);
  if (bytes.length > 4096) throw new Error("A tool input is too long for a request header.");
  return "=?base64?" + btoa(String.fromCharCode(...bytes)) + "?=";
}

function namedHeaders(schema) {
  const names = new Set();
  const specs = [];
  function scan(source, path) {
    if (!source || typeof source !== "object") return;
    if (path.length > 16) throw new Error("The tool input settings are nested too deeply.");
    if (Object.hasOwn(source, "x-mcp-header")) {
      const name = source["x-mcp-header"];
      if (!path.length || typeof name !== "string" || !headerName.test(name)
        || names.has(name.toLowerCase()) || !["string", "integer", "boolean"].includes(source.type)) {
        throw new Error("The tool declares an invalid request header.");
      }
      names.add(name.toLowerCase());
      specs.push({ name, path, type: source.type });
    }
    if (source.properties && typeof source.properties === "object") {
      for (const [key, param] of Object.entries(source.properties)) scan(param, [...path, key]);
    }
  }
  scan(schema, []);
  return specs;
}

function toolHeaders(specs, args) {
  return specs.flatMap(({ name, path, type }) => {
    let value = args;
    for (const key of path) value = value && Object.hasOwn(value, key) ? value[key] : null;
    if (value == null) return [];
    const actualType = Number.isSafeInteger(value) ? "integer" : typeof value;
    if (type !== actualType) throw new Error("The input " + path.join(".") + " needs the type " + type + ".");
    if (typeof value === "string" && new TextEncoder().encode(value).length > 4096) {
      throw new Error("The input " + path.join(".") + " is too long for a request header.");
    }
    return [["Mcp-Param-" + name, headerValue(value)]];
  });
}

export function mcpClient(address, token) {
  const endpoint = new URL(address);
  if (endpoint.protocol !== "https:" || endpoint.username || endpoint.password || endpoint.hash || endpoint.search) {
    throw new Error("Use the endpoint's HTTPS address and enter its token in the separate field.");
  }
  let idCounter = 0;
  let version = modern;
  let session;
  let earlier = false;
  let info;

  async function send(method, params, { notify = false, initializing = false, extraHeaders = [] } = {}) {
    const id = notify ? undefined : ++idCounter;
    const body = { jsonrpc: "2.0", id, method, params };
    const headers = new Headers({ Accept: "application/json, text/event-stream", "Content-Type": "application/json" });
    if (token) headers.set("Authorization", "Bearer " + token);
    if (session) headers.set("Mcp-Session-Id", session);
    if (!initializing && version !== "2025-03-26") headers.set("MCP-Protocol-Version", version);
    if (!earlier) {
      body.params = { ...params, _meta: {
        "io.modelcontextprotocol/protocolVersion": version,
        "io.modelcontextprotocol/clientInfo": client,
        "io.modelcontextprotocol/clientCapabilities": {},
      } };
      headers.set("Mcp-Method", method);
      if (method === "tools/call") headers.set("Mcp-Name", headerValue(params.name));
      for (const [key, value] of extraHeaders) headers.set(key, value);
    }
    const controller = new AbortController();
    const timeout = setTimeout(() => controller.abort(), 25_000);
    try {
      const response = await fetch(endpoint, {
        method: "POST", headers, body: JSON.stringify(body), signal: controller.signal,
        credentials: "omit", redirect: "error", cache: "no-store",
      });
      if (notify && response.status === 202) return {};
      if (!response.ok) {
        const rpc = await reply(response, id).catch(() => null);
        throw new RpcError(response.status, rpc?.error?.code, rpc?.error?.data?.supported);
      }
      const rpc = await reply(response, id);
      if (!rpc || rpc.jsonrpc !== "2.0" || rpc.id !== id) throw new Error("The server returned an invalid MCP reply.");
      if (rpc.error) throw new RpcError(response.status, rpc.error.code, rpc.error.data?.supported);
      if (!Object.hasOwn(rpc, "result")) throw new Error("The server returned no MCP result.");
      if (initializing) {
        session = response.headers.get("Mcp-Session-Id");
        if (session && !/^[\x21-\x7e]{1,1024}$/.test(session)) throw new Error("The server returned an invalid session name.");
      }
      return rpc.result;
    } catch (error) {
      if (error.name === "AbortError" || error.name === "TypeError") {
        throw new Error("This browser could not reach the MCP server. Check its HTTPS address and browser access settings.");
      }
      throw error;
    } finally { clearTimeout(timeout); }
  }

  async function connect() {
    try {
      info = await send("server/discover", {});
    } catch (error) {
      const canUseEarlier = error instanceof RpcError &&
        ((error.code === -32022 && Array.isArray(error.supported) && legacy.some((name) => error.supported.includes(name)))
          || (error.status === 400 && !rpcErrors.has(error.code)) || error.code === -32601);
      if (!canUseEarlier) throw error;
      earlier = true;
      info = await send("initialize", { protocolVersion: legacy[0], capabilities: {}, clientInfo: client }, { initializing: true });
      if (!legacy.includes(info.protocolVersion)) throw new Error("The server selected an unsupported MCP version.");
      version = info.protocolVersion;
      await send("notifications/initialized", undefined, { notify: true });
    }
    const tools = [];
    const cursors = new Set();
    let cursor;
    do {
      const response = await send("tools/list", cursor ? { cursor } : {});
      if (!Array.isArray(response.tools)) throw new Error("The server returned an invalid tool list.");
      for (const tool of response.tools.slice(0, 200 - tools.length)) {
        if (typeof tool?.name !== "string" || !toolName.test(tool.name)
          || tools.some(({ name }) => name === tool.name) || tool.inputSchema?.type !== "object") continue;
        try { tools.push({ ...tool, headers: earlier ? [] : namedHeaders(tool.inputSchema) }); }
        catch (error) { console.warn("Skipped an MCP tool with invalid header settings.", error.message); }
      }
      cursor = response.nextCursor;
      if (cursor && (typeof cursor !== "string" || cursor.length > 1024 || cursors.has(cursor))) {
        throw new Error("The server returned an invalid tool-list position.");
      }
      cursors.add(cursor);
    } while (cursor && cursors.size < 5 && tools.length < 200);
    return { tools, version, server: info.serverInfo?.name ?? info._meta?.["io.modelcontextprotocol/serverInfo"]?.name ?? endpoint.host };
  }

  return {
    connect,
    call: (tool, args) => send("tools/call", { name: tool.name, arguments: args }, {
      extraHeaders: toolHeaders(tool.headers, args),
    }),
  };
}

async function reply(response, id) {
  if (!response.body) return null;
  const streaming = response.headers.get("Content-Type")?.split(";")[0] === "text/event-stream";
  const reader = response.body.getReader();
  const decoder = new TextDecoder("utf-8", { fatal: true });
  let buffer = "";
  let bytes = 0;
  try {
    for (;;) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes += value.length;
      if (bytes > maxBytes) throw new Error("The MCP reply exceeds 1 MiB.");
      buffer += decoder.decode(value, { stream: true });
      if (streaming) {
        let boundary;
        while ((boundary = /\r?\n\r?\n/.exec(buffer))) {
          const data = buffer.slice(0, boundary.index).split(/\r?\n/).filter((line) => line.startsWith("data:"))
            .map((line) => line.slice(5).replace(/^ /, "")).join("\n");
          buffer = buffer.slice(boundary.index + boundary[0].length);
          if (!data) continue;
          const message = JSON.parse(data);
          if (message.id === id && (Object.hasOwn(message, "result") || Object.hasOwn(message, "error"))) return message;
        }
      }
    }
    buffer += decoder.decode();
    if (streaming || !buffer.trim()) return null;
    return JSON.parse(buffer);
  } finally { await reader.cancel().catch(() => {}); }
}

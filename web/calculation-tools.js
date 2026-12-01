export const scenarioMethods = ["priority", "forced_sales", "funding", "regulatory", "estimated_links", "price_fit", "portfolio_overlap"];
const details = { type: "string", description: "A BEACON JSON file as text." };
export const calculationInputs = {
  type: "object",
  properties: {
    method: { type: "string", enum: scenarioMethods },
    input_json: details,
    settings_json: details,
    saved_fit_json: details,
  },
  additionalProperties: false,
  required: ["method", "input_json"],
};

export function toolJson(value, label, limit = 512 * 1024) {
  if (typeof value !== "string" || new TextEncoder().encode(value).length > limit) {
    throw new Error("Provide a smaller " + label + " in JSON.");
  }
  let input;
  try { input = JSON.parse(value); }
  catch { throw new Error("The " + label + " contains invalid JSON."); }
  if (!input || typeof input !== "object" || Array.isArray(input)) throw new Error("The " + label + " needs a JSON object.");
  return input;
}

export const scenarioReplayInputs = {
  type: "object",
  properties: { method: calculationInputs.properties.method, report_json: details },
  additionalProperties: false,
  required: ["method", "report_json"],
};

export function calculate(run, kind, { input, settings, saved_fit } = {}) {
  if (!scenarioMethods.includes(kind)) throw new Error("Choose a listed calculation.");
  return run({ action: "scenario_summary", kind, input, settings, saved_fit });
}

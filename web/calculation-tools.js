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

export async function calculate(run, kind, { input, settings, saved_fit } = {}) {
  if (!scenarioMethods.includes(kind)) throw new Error("Choose a listed calculation.");
  const result = await run({ action: "scenario", kind, input, settings, saved_fit });
  if (kind === "price_fit") {
    const verification = await run({ action: "check_price_fit", report: result });
    return {
      method: result.method, checksum: result.input_sha256, currency: result.input.currency,
      fit_through: result.input.fit_through, evaluate_through: result.input.evaluate_through,
      fit_events: result.fit_events, later_events: result.check_events, robust: result.robust_fit,
      ordinary: result.least_squares, no_impact: result.no_impact, verification,
    };
  }
  if (kind === "portfolio_overlap") {
    const { input } = result.case;
    return { method: result.recipe, input_checksum: result.input_sha256, observed_on: input.observed_on,
      currency: input.currency, scale: input.scale, quality: result.quality, system: result.system,
      focus: result.unwind, source: input.source };
  }
  const receipt = {
    method: kind, solver: result.solver_version, input_checksum: result.input_digest,
    result_checksum: result.scenario_digest,
  };
  switch (kind) {
    case "priority":
      return { ...receipt, currency: result.inputs.unit, known_by: result.inputs.as_of,
        ...payments(result.result) };
    case "forced_sales": {
      const engine = (caseResult) => ({ outcome: caseResult.outcome, rounds: caseResult.rounds.length,
        payments: payments(caseResult.terminal?.clearing) });
      return { ...receipt, currency: result.inputs.network.unit, known_by: result.inputs.network.as_of,
        with_price_changes: engine(result.coupled), without_price_changes: engine(result.zero_impact), feedback: result.feedback && {
          added_shortfall: result.feedback.added_shortfall, added_capital_loss: result.feedback.added_capital_loss,
          additional_defaults: result.feedback.additional_defaults.length,
        } };
    }
    case "funding": {
      const outcomes = {};
      for (const { with_margin_feedback } of result.holders) {
        const status = with_margin_feedback.outcome;
        outcomes[status] = (outcomes[status] ?? 0) + 1;
      }
      return { ...receipt, positions: result.holders.length, margin_feedback_outcomes: outcomes };
    }
    case "regulatory": {
      const below = (side) => Object.fromEntries(["lcr", "nsfr", "leverage"].map((key) =>
        [key, result.results.filter((row) => row[side][key].status === "below_threshold").length]));
      return { ...receipt, currency: result.inputs.unit, known_by: result.inputs.as_of,
        institutions: result.results.length, below_threshold_before: below("before"), below_threshold_after: below("after") };
    }
    case "estimated_links": {
      const outcome = (estimate) => ({ status: estimate.status, links: estimate.liabilities.length, payments: payments(estimate.clearing) });
      return { ...receipt, currency: result.inputs.unit, known_by: result.inputs.as_of,
        maximum_entropy: outcome(result.maximum_entropy), sparse: outcome(result.sparse),
        draws: result.draws.length, range: result.structural_bands };
    }
  }
}

function payments(result) {
  return result ? {
    total_owed: result.total_nominal, total_paid: result.total_paid,
    unpaid: result.total_shortfall, converged: result.converged,
    residual: result.residual_max_abs,
  } : null;
}

const number = new Intl.NumberFormat("en-US", { maximumFractionDigits: 4 });
const format = (value) => value == null ? "Unavailable" : number.format(value);
const percent = (value) => value == null ? "Unavailable" : format(value * 100) + "%";
const outcomes = {
  converged: "Settled",
  round_limit: "Round limit reached",
  price_floor: "Price fell to its floor",
  unsettled_clearing: "Payments did not settle",
  equilibrium: "Settled",
  capital_exhausted: "Capital exhausted",
  non_positive_price: "Price reached zero",
  iteration_limit: "Iteration limit reached",
  reconciled: "Balances matched",
};
const outcome = (status) => outcomes[status] ?? status.replaceAll("_", " ");

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function table(title, headers, rows) {
  const container = document.createElement("div");
  container.className = "table-wrap";
  container.tabIndex = 0;
  container.setAttribute("role", "region");
  container.setAttribute("aria-label", title);
  const grid = document.createElement("table");
  grid.createCaption().textContent = title;
  const header = grid.createTHead().insertRow();
  for (const label of headers) {
    const cell = text("th", label);
    cell.scope = "col";
    header.append(cell);
  }
  const body = grid.createTBody();
  for (const values of rows) {
    const row = body.insertRow();
    for (const value of values) row.insertCell().textContent = value;
  }
  container.append(grid);
  return container;
}

export function scenarioResult(view, kind, report, fitCheck) {
  const results = [];
  switch (kind) {
    case "priority": {
      const { result, inputs } = report;
      results.push(text("p", format(result.total_shortfall) + " " + inputs.unit + " unpaid · "
        + result.iterations + " iterations · " + (result.converged ? "Settled" : "Unsettled")));
      results.push(table("Payments by institution (" + inputs.unit + ")", ["Institution", "Owes", "Paid", "Unpaid"],
        result.institutions.map((row) => [row.institution, format(row.nominal), format(row.paid), format(row.shortfall)])));
      break;
    }
    case "forced_sales": {
      const { coupled, zero_impact, inputs } = report;
      results.push(table("How sale prices affect payments", ["Case", "Outcome", "Rounds", "Unpaid (" + inputs.network.unit + ")"],
        [["Sales move prices", coupled], ["Sales leave prices fixed", zero_impact]].map(([name, result]) =>
          [name, outcome(result.outcome.status), String(result.rounds.length), format(result.terminal?.clearing.total_shortfall)])));
      results.push(table("Asset price comparison (" + inputs.network.unit + ")", ["Asset", "Initial", "Sales move prices", "Prices fixed"],
        inputs.assets.map((asset, index) => [asset.id, format(asset.initial_price), format(coupled.terminal?.prices[index]),
          format(zero_impact.terminal?.prices[index])])));
      break;
    }
    case "funding": {
      const driver = report.inputs.driver;
      const unit = driver.kind === "price_shock" ? driver.unit : driver.network.unit;
      results.push(table("Funding outcomes (" + unit + ")", ["Institution", "Asset", "Fixed margin price", "Changing margin price", "Outcome"],
        report.holders.map((row) => [row.institution, row.asset, format(row.fixed_margin.price),
          format(row.with_margin_feedback.price), outcome(row.with_margin_feedback.outcome)])));
      break;
    }
    case "regulatory":
      results.push(text("p", "Each cell shows the ratio before and after stress. The saved result includes the applied thresholds."));
      results.push(table("Balance sheet ratios", ["Institution", "Liquidity", "Stable funding", "Leverage"],
        report.results.map((row) => [row.institution, ...["lcr", "nsfr", "leverage"].map((id) =>
          percent(row.before[id].value) + " → " + percent(row.after[id].value))])));
      break;
    case "estimated_links": {
      const variants = [["Balanced across more links", report.maximum_entropy], ["Fewer links", report.sparse]];
      results.push(table("Estimated exposures", ["Method", "Links", "Balance check", "Unpaid (" + report.inputs.unit + ")"],
        variants.map(([name, result]) => [name, String(result.liabilities.length), outcome(result.status),
          format(result.clearing?.converged ? result.clearing.total_shortfall : null)])));
      if (report.structural_bands) {
        results.push(table("Range across " + report.draws.length + " possible networks", ["Percentile", "Unpaid (" + report.inputs.unit + ")", "Defaults"],
          report.structural_bands.map((band) => [String(band.percentile), format(band.total_shortfall), format(band.default_count)])));
      } else {
        results.push(text("p", "A range across possible networks is unavailable. Inspect the balance checks and solver details."));
      }
      break;
    }
    case "price_fit": {
      const units = report.input.currency + " per unit";
      const timeline = text("p", report.fit_events + " sales used for fitting · " + report.check_events
        + " later sales used to check performance.");
      results.push(timeline, table("Average price error (" + units + ")", ["Fit", "During fitting", "On later sales"],
        [["Fit that limits outlier influence", report.robust_fit], ["Ordinary fit", report.least_squares], ["No price change", report.no_impact]]
          .map(([name, fit]) => [name, format(fit.fit_mean_absolute_error), format(fit.check_mean_absolute_error)])));
      const use = text("p", fitCheck.usable ? "Passed the check for use in forced sales." : fitCheck.reason);
      if (!fitCheck.usable) use.className = "loss";
      results.push(use);
      results.push(text("p", "Fitting cutoff " + report.input.fit_through + " · evaluation cutoff "
        + report.input.evaluate_through + " · largest fitted sale " + format(report.largest_fitted_sale) + " units."));
      results.push(text("p", report.records_after_fit_receipt + " fitting records and " + report.records_after_evaluation_receipt
        + " evaluation records arrived after their cutoffs."));
      break;
    }
  }
  view.replaceChildren(...results);
}

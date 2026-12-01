import { table } from "./table.js";

const number = new Intl.NumberFormat("en", { maximumFractionDigits: 2 });
const percent = new Intl.NumberFormat("en", { style: "percent", maximumFractionDigits: 1 });
const format = (value) => number.format(value);
const share = (value) => percent.format(value);

function text(tag, value) {
  const node = document.createElement(tag);
  node.textContent = value;
  return node;
}

function description(label, control) {
  const line = text("label", label);
  line.append(control);
  return line;
}

export function portfolioResult(view, report, update) {
  const { input, settings } = report.case;
  const { quality, system, unwind } = report;
  const money = input.currency + " " + input.scale;
  const names = new Map(input.institutions.map(({ id, name }) => [id, name]));
  const stats = text("dl", "");
  stats.className = "portfolio-stats";
  for (const [label, value] of [
    ["Positions dated", input.observed_on],
    ["Gross positions", format(system.gross_exposure) + " " + money],
    ["Shared holdings score", share(system.normalized_crowding)],
  ]) {
    const row = text("div", "");
    row.append(text("dt", label), text("dd", value));
    stats.append(row);
  }
  const score = text("p", "The score rises when positions are spread more evenly across institutions. It accounts for how many institutions are included.");
  score.className = "quiet";
  const coverage = text("p", quality.retained_institutions + " of " + input.institutions.length + " institutions · "
    + quality.retained_instruments + " of " + input.instruments.length + " position groups · "
    + quality.missing_positions + " missing positions");
  const omitted = text("div", "");
  omitted.className = "quiet";
  if (quality.excluded_institutions.length) {
    omitted.append(text("p", "Institutions excluded for missing data · "
      + quality.excluded_institutions.map((id) => names.get(id)).join(", ")));
  }
  if (quality.excluded_instruments.length) {
    const excluded = new Set(quality.excluded_instruments);
    omitted.append(text("p", "Position groups excluded for missing data · "
      + input.instruments.filter(({ id }) => excluded.has(id)).map(({ name }) => name).join(", ")));
  }

  const holderCheck = document.createElement("section");
  const position = document.createElement("select");
  for (const { column } of report.instruments) {
    const { id, name } = input.instruments[column];
    position.add(new Option(name, id));
  }
  if (settings.unwind) position.value = settings.unwind.instrument;
  const minimum = document.createElement("input");
  Object.assign(minimum, { type: "number", min: "0", max: "100", step: "any", required: true,
    inputMode: "decimal", value: String(Number(((settings.unwind?.minimum_share ?? 0.25) * 100).toPrecision(12))) });
  const form = document.createElement("form");
  form.className = "portfolio-filter";
  const apply = text("button", "Recalculate holders");
  form.append(description("Position group", position), description("Minimum share (%)", minimum), apply);
  form.addEventListener("submit", (event) => {
    event.preventDefault();
    void update({ instrument: position.value, minimum_share: minimum.valueAsNumber / 100 }, apply);
  });
  holderCheck.append(text("h3", "Who holds a large position?"), text("p",
    "Choose a group and a minimum share of each institution’s gross positions in the dataset. The result measures holdings that meet this rule. Price changes and forced sales are outside this calculation."), form);
  if (unwind) {
    const name = input.instruments.find(({ id }) => id === unwind.instrument).name;
    const amount = format(unwind.gross_exposure) + " " + money;
    const count = unwind.holders.length;
    const line = text("p", count + " " + (count === 1 ? "institution holds" : "institutions hold") + " "
      + amount + " in " + name + " at or above the " + share(unwind.minimum_share) + " cutoff.");
    line.className = "portfolio-holder-result";
    holderCheck.append(line, text("p", share(unwind.share_of_instrument) + " of the included holdings in " + name + "."));
    if (count) {
      const holders = table("Institutions meeting the cutoff", ["Institution", "Position (" + money + ")", "Share of own positions"],
        unwind.holders.map((holder) => [names.get(holder.institution), format(holder.position), share(holder.share_of_portfolio)]));
      holders.classList.add("portfolio-table");
      holderCheck.append(holders);
    }
  }

  const pairs = [...report.pairs].sort((a, b) => b.signed_cosine - a.signed_cosine || a.left - b.left || a.right - b.right);
  const pairDetails = text("details", "");
  pairDetails.append(text("summary", "Compare institutions"));
  if (pairs.length) {
    const comparisons = table("Highest similarity scores", ["Institution pair", "Similarity", "Same side"],
      pairs.slice(0, 12).map((row) => [input.institutions[row.left].name + " / " + input.institutions[row.right].name,
        share(row.signed_cosine), share(row.same_side_overlap)]));
    comparisons.classList.add("portfolio-table");
    pairDetails.append(text("p",
      "A score near 100% means two institutions allocate their positions in similar proportions and directions. The same-side share shows how many position groups they hold in the same direction out of all groups either holds."),
      comparisons);
  } else {
    pairDetails.append(text("p", "A pair needs at least two institutions with usable positions."));
  }
  const positions = text("details", "");
  positions.append(text("summary", "Compare position groups"), text("p",
    "The equivalent number of equal holders decreases when a few holders account for most of a group."),
    table("Concentration by group", ["Position group", "Gross (" + money + ")", "Holders", "Equal holders", "Concentration"],
      [...report.instruments].sort((a, b) => b.gross_exposure - a.gross_exposure).map((row) =>
        [input.instruments[row.column].name, format(row.gross_exposure), String(row.holders),
          format(row.effective_holders), share(row.concentration)])));
  const evidence = text("details", "");
  evidence.append(text("summary", "Source and coverage"), text("p", input.source.name), text("p", input.source.scope));
  if (input.source.published_on) evidence.append(text("p", "Published " + input.source.published_on));
  if (input.source.url) {
    const source = text("a", "Open the original publication data");
    source.href = input.source.url;
    evidence.append(source);
  }
  evidence.append(omitted, text("p", "Input checksum " + report.input_sha256));
  view.replaceChildren(stats, score, coverage, holderCheck, pairDetails, positions, evidence);
}

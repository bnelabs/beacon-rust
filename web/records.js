import { table } from "./table.js";

const date = (value) => value ?? "Unknown";
const amount = (value) => value == null ? "Missing" : String(value);
const dataKind = { reported: "Reported data", estimated: "Estimated data", synthetic: "Fictional data" };
const pageSize = 50;

function text(tag, value, className) {
  const node = document.createElement(tag);
  node.textContent = value;
  if (className) node.className = className;
  return node;
}

function inspectRows(heading, headers, values, toRow) {
  if (!values.length) return text("p", "No records were available by this cutoff.");
  const content = document.createElement("div");
  const grid = document.createElement("div");
  const controls = document.createElement("div");
  controls.className = "record-pages";
  const previous = text("button", "Previous");
  const next = text("button", "Next");
  previous.type = next.type = "button";
  const position = text("span", "", "quiet");
  position.setAttribute("role", "status");
  controls.append(previous, next, position);
  let offset = 0;
  function render() {
    const to = Math.min(offset + pageSize, values.length);
    grid.replaceChildren(table(heading, headers, values.slice(offset, to).map(toRow)));
    position.textContent = (offset + 1) + "–" + to + " of " + values.length;
    previous.disabled = offset === 0;
    next.disabled = to === values.length;
  }
  previous.addEventListener("click", () => { offset -= pageSize; render(); });
  next.addEventListener("click", () => { offset += pageSize; render(); });
  render();
  content.append(grid);
  if (values.length > pageSize) content.append(controls);
  return content;
}

export function recordsView(vintage) {
  const { observations, network, manifest } = vintage;
  const wrapper = document.getElementById("data-evidence");
  const missing = observations.filter(({ data }) => data.value == null).length;
  document.getElementById("records-description").textContent = dataKind[manifest.data_kind] + " · "
    + observations.length + (observations.length === 1 ? " observation" : " observations") + " · " + missing + " reported without a value.";
  document.getElementById("observation-records").replaceChildren(inspectRows(
    "Source observations", ["Series", "Period", "Revision", "Value", "Unit", "Provider publication", "First seen", "Certified"],
    observations, ({ data, receipt }) => [
      data.provider + " · " + data.series_key, data.period, data.revision, amount(data.value),
      data.unit.replaceAll("_", " "), date(data.published_at), receipt.first_seen_at, receipt.certified_at,
    ],
  ));
  const claims = document.getElementById("network-records");
  if (!network) {
    claims.replaceChildren(text("p", "No certified payment network was available by this cutoff."));
  } else {
    const { data, receipt } = network;
    claims.replaceChildren(
      text("p", manifest.network.provider + " · " + manifest.network.network_key),
      text("p", "Period " + data.period + " · revision " + data.revision + " · provider publication " + date(data.published_at)),
      text("p", "First seen " + receipt.first_seen_at + " · certified " + receipt.certified_at),
      inspectRows("Who owes whom (" + manifest.network.unit + ")", ["Debtor", "Creditor", "Amount"],
        data.liabilities, ({ debtor, creditor, amount: amountOwed }) => [debtor, creditor, amount(amountOwed)]),
      inspectRows("Starting cash (" + manifest.network.unit + ")", ["Institution", "Amount"],
        data.endowments, (row) => [row.institution, amount(row.amount)]),
    );
  }
  document.getElementById("data-map").hidden = !network;
  wrapper.hidden = false;
}

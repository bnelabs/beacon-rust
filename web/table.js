export function table(title, headers, rows) {
  const container = document.createElement("div");
  container.className = "table-wrap";
  container.tabIndex = 0;
  container.setAttribute("role", "region");
  container.setAttribute("aria-label", title);
  const grid = document.createElement("table");
  grid.createCaption().textContent = title;
  const header = grid.createTHead().insertRow();
  for (const label of headers) {
    const cell = document.createElement("th");
    cell.textContent = label;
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

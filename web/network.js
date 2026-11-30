const studyCoords = [
  ["AT", "AUT", 48.208, 16.374], ["AU", "AUS", -35.283, 149.128],
  ["BE", "BEL", 50.848, 4.352], ["DE", "DEU", 52.520, 13.405],
  ["ES", "ESP", 40.417, -3.704], ["FR", "FRA", 48.856, 2.352],
  ["GB", "GBR", 51.507, -0.128], ["IE", "IRL", 53.350, -6.260],
  ["JP", "JPN", 35.676, 139.650], ["US", "USA", 38.907, -77.037],
].map(([institution, country, latitude, longitude]) => ({ institution, country, latitude, longitude }));

let outlineRequest;
export function landOutlines() {
  if (!outlineRequest) {
    outlineRequest = fetch(new URL("./assets/natural-earth-land-lines.json", import.meta.url))
      .then((response) => {
        if (!response.ok) throw new Error("The map outlines could not be loaded.");
        return response.json();
      })
      .catch((error) => { outlineRequest = undefined; throw error; });
  }
  return outlineRequest;
}

export function networkPanel(panel, run, publicStudy = false) {
  const canvas = panel.querySelector("canvas");
  const source = panel.querySelector('input[type="file"]');
  const selection = panel.querySelector(".map-controls select");
  const status = panel.querySelector(".map-status");
  const evidence = panel.querySelector(".map-evidence");
  let report;
  let validated;
  let version = 0;

  async function render() {
    if (!panel.open || !report) return;
    const current = ++version;
    const { links, scope } = report;
    try {
      if (!publicStudy && !validated) {
        canvas.hidden = true;
        selection.hidden = true;
        evidence.textContent = "";
        status.textContent = "Choose a location file for this network. Scope " + scope + ".";
        return;
      }
      const locations = publicStudy ? studyCoords : validated.institutions;
      const outlines = await landOutlines();
      if (current !== version) return;
      const byId = new Map(locations.map((location) => [location.institution, location]));
      const mapped = links.filter(({ debtor, creditor }) => byId.has(debtor) && byId.has(creditor));
      const active = selection.value;
      const visible = mapped.filter(({ debtor, creditor }) => !active || debtor === active || creditor === active)
        .sort((a, b) => b.amount - a.amount).slice(0, 60);
      canvas.hidden = false;
      selection.hidden = false;
      draw(canvas, outlines, byId, visible, active);
      status.textContent = visible.length + " links shown · " + mapped.length + " of " + links.length + " have both locations.";
      evidence.textContent = publicStudy ? "Banking systems are placed at their capitals. Map outlines by Natural Earth." :
        "Locations from " + validated.source + " · known by " + validated.available_at + " · outlines by Natural Earth.";
    } catch (error) {
      if (current !== version) return;
      status.textContent = error.message;
    }
  }

  function options(locations) {
    selection.replaceChildren(new Option("All", ""), ...locations.map(({ institution }) => new Option(institution, institution)));
  }

  if (publicStudy) options(studyCoords);
  if (source) source.addEventListener("change", async () => {
    const file = source.files[0];
    if (!file || !report) return;
    if (file.size > 1024 * 1024) { status.textContent = "Choose a location file no larger than 1 MiB."; return; }
    const current = report;
    try {
      const document = await file.text();
      const checked = await run({ action: "locations", document, scope: current.scope, cutoff: current.cutoff });
      if (current !== report) return;
      validated = checked;
      options(checked.institutions);
      await render();
    } catch (error) { status.textContent = error.message; }
  });
  selection.addEventListener("change", render);
  panel.addEventListener("toggle", render);
  if (typeof ResizeObserver === "function") new ResizeObserver(render).observe(panel);
  return {
    update(value) {
      if (report?.scope !== value.scope || report?.cutoff !== value.cutoff) {
        validated = undefined;
        if (source) source.value = "";
      }
      report = value;
      void render();
    },
  };
}

function draw(canvas, outlines, points, links, active) {
  const width = canvas.clientWidth;
  const height = canvas.clientHeight;
  const ratio = Math.min(devicePixelRatio || 1, 2);
  canvas.width = Math.round(width * ratio);
  canvas.height = Math.round(height * ratio);
  const context = canvas.getContext("2d");
  if (!context || !width || !height) return;
  context.scale(ratio, ratio);
  context.fillStyle = "#e8f0ee";
  context.fillRect(0, 0, width, height);
  const position = (lon, lat) => [(lon + 180) / 360 * width, (85 - lat) / 170 * height];
  context.strokeStyle = "#9db7b2";
  context.lineWidth = .75;
  for (const outline of outlines) {
    context.beginPath();
    outline.forEach(([lon, lat], index) => {
      const [x, y] = position(lon, lat);
      if (index) context.lineTo(x, y);
      else context.moveTo(x, y);
    });
    context.stroke();
  }
  context.strokeStyle = "#1d605980";
  for (const { debtor, creditor, amount } of links) {
    const start = points.get(debtor);
    const end = points.get(creditor);
    const [x1, y1] = position(start.longitude, start.latitude);
    const [x2, y2] = position(end.longitude, end.latitude);
    context.lineWidth = Math.max(.55, Math.sqrt(amount / Math.max(links[0].amount, 1)) * 2.4);
    context.beginPath();
    context.moveTo(x1, y1);
    context.lineTo(x2, y2);
    context.stroke();
  }
  for (const [id, { longitude, latitude }] of points) {
    const [x, y] = position(longitude, latitude);
    context.fillStyle = id === active ? "#963523" : "#182733";
    context.beginPath();
    context.arc(x, y, id === active ? 4.5 : 2.7, 0, 2 * Math.PI);
    context.fill();
  }
}

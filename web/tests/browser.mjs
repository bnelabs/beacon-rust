import assert from "node:assert/strict";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { extname, resolve, sep } from "node:path";
import test, { after } from "node:test";
import { chromium, devices, webkit } from "playwright";

const root = resolve("dist/site");
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".png": "image/png" };
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, "http://127.0.0.1").pathname;
  if (!pathname.startsWith("/beacon-rust/")) return response.writeHead(404).end();
  const name = pathname.slice("/beacon-rust/".length) || "index.html";
  const path = resolve(root, name);
  if (!path.startsWith(root + sep)) return response.writeHead(404).end();
  try {
    const bytes = await readFile(path);
    response.writeHead(200, { "Content-Type": types[extname(path)] ?? "application/octet-stream" }).end(bytes);
  } catch {
    response.writeHead(404).end();
  }
});
await new Promise((ready) => server.listen(0, "127.0.0.1", ready));
after(() => server.close());
const origin = "http://127.0.0.1:" + server.address().port;
const url = origin + "/beacon-rust/";
const datasetFiles = [["manifest", "manifest.json"], ["observations", "observations.csv"], ["exposures", "exposures.csv"]];

async function importDataset(page) {
  await page.getByRole("link", { name: "Import data" }).click();
  for (const [input, file] of datasetFiles) {
    await page.locator("#" + input).setInputFiles("examples/bis-march-2023/" + file);
  }
  await page.getByRole("button", { name: "Check and import" }).click();
  await page.getByText(/Checked and saved 1 observations and 1 network versions/).waitFor();
}

test("local app at the Pages path runs the study, imports CSVs and restarts offline", { timeout: 90_000 }, async () => {
  const browser = await chromium.launch();
  await mkdir("dist/browser-review", { recursive: true });
  try {
    const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
    await context.addInitScript(() => {
      window.testPublicTools = {};
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => { window.testPublicTools[tool.name] = tool; } },
      });
    });
    const page = await context.newPage();
    const errors = [];
    const external = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("request", (request) => { if (!request.url().startsWith(origin) && !request.url().startsWith("blob:")) external.push(request.url()); });
    await page.goto(url + "#study");
    await page.getByRole("button", { name: "Run baseline" }).click();
    await page.getByText("0.00 billion USD", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Run France funding freeze" }).click();
    await page.getByText("154.72 billion USD", { exact: true }).waitFor();
    await page.getByText("unpaid · 8 of 10 systems fell short", { exact: true }).waitFor();
    assert.equal(await page.locator("#study-table tbody tr").count(), 10);
    const [names, assisted] = await page.evaluate(async () => {
      const tools = window.testPublicTools;
      const reply = await tools.beacon_run_march_2023_study.execute({ scenario: "france_funding_freeze" });
      return [Object.keys(tools).sort(), JSON.parse(reply.content[0].text)];
    });
    assert.deepEqual(names, ["beacon_read_model_cards", "beacon_run_march_2023_study"]);
    assert.equal(assisted.result.institutions.filter((row) => row.defaulted).length, 8);
    const [result] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Save JSON" }).click()]);
    assert.equal(result.suggestedFilename(), "bis-march-2023-result.json");
    for (const [label, extension] of [["Save PDF", ".pdf"], ["Save workbook", ".xlsx"]]) {
      const [report] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: label }).click()]);
      assert.ok(report.suggestedFilename().endsWith(extension));
    }
    await page.screenshot({ path: "dist/browser-review/study-desktop.png", fullPage: true });
    await page.setViewportSize({ width: 395, height: 855 });
    await page.screenshot({ path: "dist/browser-review/study-mobile.png", fullPage: true });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    const [total, visible] = await page.locator("#study-table").evaluate((region) => [region.scrollWidth, region.clientWidth]);
    assert.ok(total <= visible, "Mobile table width " + total + " exceeds the visible width " + visible);
    await page.getByText("Exposure map", { exact: true }).click();
    await page.getByText("60 links shown · 90 of 90 have both locations.", { exact: true }).waitFor();
    await page.getByLabel("Banking system").selectOption("FR");
    await page.getByText("18 links shown · 90 of 90 have both locations.", { exact: true }).waitFor();
    await importDataset(page);
    await page.locator("#cutoff").fill("2023-03-31");
    await page.getByRole("button", { name: "Inspect data" }).click();
    await page.getByText(/No certified payment network was available/).waitFor();
    await page.getByRole("link", { name: "Workspaces" }).click();
    await page.getByText("The browser has saved the app for offline use.").waitFor();
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.goto(url + "#study");
    await page.reload();
    await page.getByRole("button", { name: "Run France funding freeze" }).click();
    await page.getByText("154.72 billion USD", { exact: true }).waitFor();
    await page.getByRole("link", { name: "Import data" }).click();
    await page.locator("#dataset").selectOption("bis-march-2023");
    assert.deepEqual(errors, []);
    assert.deepEqual(external, []);
  } finally {
    await browser.close();
  }
});

for (const [name, engine, profile] of [["iPhone WebKit", webkit, "iPhone 15"], ["Android Chromium", chromium, "Pixel 7"]]) {
  test(name + " imports, clears a saved dataset and reopens it offline", { timeout: 75_000 }, async () => {
    assert.ok(devices[profile], "Missing tracked mobile device " + profile);
    const browser = await engine.launch();
    try {
      const context = await browser.newContext(devices[profile]);
      const page = await context.newPage();
      await page.goto(url);
      await importDataset(page);
      await page.getByRole("button", { name: "Run clearing" }).click();
      await page.getByText("0 USD unpaid", { exact: true }).waitFor();
      assert.equal(await page.locator("#data-table tbody tr").count(), 10);
      await page.getByRole("link", { name: "Workspaces" }).click();
      await page.getByText("The browser has saved the app for offline use.").waitFor();
      await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
      await context.setOffline(true);
      await page.goto(url + "#data");
      await page.reload();
      await page.locator("#dataset").selectOption("bis-march-2023");
      await page.getByRole("button", { name: "Run clearing" }).click();
      await page.getByText("0 USD unpaid", { exact: true }).waitFor();
      await page.getByRole("button", { name: "Save as a job" }).click();
      await page.getByRole("button", { name: "Process queued jobs" }).click();
      await page.getByText("1 job completed.", { exact: true }).waitFor();
    } finally {
      await browser.close();
    }
  });
}

test("the monitoring page keeps a certified alert and receipt after restart", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    let requests = 0;
    await context.route(/^https:\/\/markets\.newyorkfed\.org\/api\/rates\/secured\/sofr\/search\.json\?/, async (route) => {
      requests++;
      const request = new URL(route.request().url());
      const [month, day, year] = request.searchParams.get("endDate").split("/");
      await route.fulfill({
        json: { refRates: [{ effectiveDate: year + "-" + month + "-" + day, type: "SOFR", percentRate: 3.13 }] },
        headers: { "Access-Control-Allow-Origin": origin },
      });
    });
    const page = await context.newPage();
    await page.goto(url + "#monitoring");
    await page.getByLabel("Series", { exact: true }).selectOption("nyfed-sofr");
    await page.getByRole("heading", { name: "US secured overnight rate", exact: true }).waitFor();
    await page.getByLabel("Record an alert").selectOption("at_or_above");
    await page.getByLabel("Threshold in series units").fill("3");
    await page.getByRole("button", { name: "Save rules" }).click();
    await page.getByText("Rules saved for this workspace.").waitFor();
    await page.getByRole("button", { name: "Refresh from source" }).click();
    await page.waitForFunction(() => {
      const message = document.getElementById("feed-status").textContent;
      return message && !message.startsWith("Requesting");
    }, null, { timeout: 15_000 });
    assert.equal(requests, 1);
    assert.match(await page.locator("#feed-status").innerText(), /new or revised observations/);
    await page.locator("#feed-summary").filter({ hasText: "3.13 %" }).waitFor();
    await page.getByText("Alert history", { exact: true }).click();
    await page.locator("#feed-alerts summary").first().waitFor();
    const alert = await page.locator("#feed-alerts summary").first().innerText();
    assert.ok(alert.startsWith("3.13 %"));
    await page.reload();
    await page.getByLabel("Series", { exact: true }).selectOption("nyfed-sofr");
    await page.locator("#feed-summary").filter({ hasText: "3.13 %" }).waitFor();
    assert.equal(requests, 1, "Reopening should only read the certified cached values.");
  } finally {
    await browser.close();
  }
});

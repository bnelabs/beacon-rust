import assert from "node:assert/strict";
import { createServer } from "node:http";
import { mkdir, readFile } from "node:fs/promises";
import { extname, resolve, sep } from "node:path";
import test from "node:test";
import { chromium } from "playwright";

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

test("local app at the Pages path runs the study, imports CSVs and restarts offline", { timeout: 90_000 }, async () => {
  const browser = await chromium.launch();
  const origin = "http://127.0.0.1:" + server.address().port;
  await mkdir("dist/browser-review", { recursive: true });
  try {
    const context = await browser.newContext({ viewport: { width: 1440, height: 1000 } });
    const page = await context.newPage();
    const errors = [];
    const external = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("request", (request) => { if (!request.url().startsWith(origin) && !request.url().startsWith("blob:")) external.push(request.url()); });
    const url = origin + "/beacon-rust/";
    await page.goto(url);
    await page.getByRole("button", { name: "Run baseline" }).click();
    await page.getByText("0.00 billion USD", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Run France funding freeze" }).click();
    await page.getByText("154.72 billion USD", { exact: true }).waitFor();
    await page.getByText("unpaid · 8 of 10 systems fell short", { exact: true }).waitFor();
    assert.equal(await page.locator("#study-table tbody tr").count(), 10);
    const [result] = await Promise.all([page.waitForEvent("download"), page.getByRole("button", { name: "Save JSON" }).click()]);
    assert.equal(result.suggestedFilename(), "bis-march-2023-result.json");
    await page.screenshot({ path: "dist/browser-review/study-desktop.png", fullPage: true });
    await page.setViewportSize({ width: 395, height: 855 });
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    assert.equal(await page.locator("#study-table").evaluate((region) => region.scrollWidth <= region.clientWidth), true);
    await page.screenshot({ path: "dist/browser-review/study-mobile.png", fullPage: true });
    await page.getByRole("link", { name: "Import data" }).click();
    for (const [input, file] of [["manifest", "manifest.json"], ["observations", "observations.csv"], ["exposures", "exposures.csv"]]) {
      await page.locator("#" + input).setInputFiles("examples/bis-march-2023/" + file);
    }
    await page.getByRole("button", { name: "Check and import" }).click();
    await page.getByText(/Checked and saved 1 observations and 1 network versions/).waitFor();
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
    server.close();
  }
});

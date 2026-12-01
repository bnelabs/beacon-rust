import assert from "node:assert/strict";
import { createServer } from "node:http";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { extname, resolve, sep } from "node:path";
import test, { after } from "node:test";
import { chromium, devices, webkit } from "playwright";
import { mockFunding, providerFixture, selection as fundingSelection, stressDay } from "./liquidity-fixture.mjs";

const root = resolve("dist/site");
const types = { ".html": "text/html", ".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".png": "image/png", ".json": "application/json", ".webmanifest": "application/manifest+json" };
let serviceWorkerRevision = false;
const server = createServer(async (request, response) => {
  const pathname = new URL(request.url, "http://127.0.0.1").pathname;
  if (!pathname.startsWith("/beacon-rust/")) return response.writeHead(404).end();
  const name = pathname.slice("/beacon-rust/".length) || "index.html";
  const path = resolve(root, name);
  if (!path.startsWith(root + sep)) return response.writeHead(404).end();
  try {
    let bytes = await readFile(path);
    if (name === "service-worker.js" && serviceWorkerRevision) {
      bytes = Buffer.from(bytes.toString().replace(/const cacheName = "[^"]+";/, 'const cacheName = "beacon-rust-test-update";'));
    }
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

test("New York Fed reverse repos refresh and reopen on mobile with the same receipt", { timeout: 45_000 }, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const live = process.env.BEACON_REVIEW_REVERSE_REPOS === "true";
    const daysAgo = (days) => new Date(Date.now() - days * 86_400_000).toISOString().slice(0, 10);
    if (!live) {
      const fixture = JSON.parse(await readFile("fixtures/monitoring/nyfed-overnight-rrp.json", "utf8"));
      for (const operation of fixture.repo.operations)
        operation.operationDate = daysAgo(operation.operationDate === "2025-01-08" ? 3 : 1);
      await page.addInitScript((body) => {
        const original = globalThis.fetch;
        globalThis.reverseRepoTestRequests = [];
        globalThis.fetch = (resource, init) => {
          const request = new URL(resource, location.href);
          if (request.hostname !== "markets.newyorkfed.org" || request.pathname !== "/api/rp/results/search.json")
            return original(resource, init);
          globalThis.reverseRepoTestRequests.push(request.href);
          return Promise.resolve(new Response(body, { headers: { "Content-Type": "application/json" } }));
        };
      }, JSON.stringify(fixture));
    }
    await page.goto(url + "#monitoring");
    const panel = page.locator("#monitoring");
    const series = page.locator("#feed-select");
    await series.selectOption("nyfed-overnight-rrp");
    await panel.getByRole("heading", { name: "Overnight reverse repos", exact: true }).waitFor();
    const refresh = panel.getByRole("button", { name: "Refresh from source" });
    await refresh.click();
    await page.waitForFunction(() => {
      const status = document.querySelector("#feed-status");
      return status?.classList.contains("error") || /observations|Could not reach|could not be reached|HTTP/.test(status?.textContent);
    }, undefined, { timeout: 15_000 });
    const status = await page.locator("#feed-status").textContent();
    assert.match(status, /^[1-9]\d* new or revised observations\.$/);
    const summary = await page.locator("#feed-summary").textContent();
    assert.match(summary, /billion USD/);
    const rows = page.locator("#feed-observations tbody tr");
    const firstRows = await rows.allTextContents();
    if (!live) {
      const requests = await page.evaluate(() => globalThis.reverseRepoTestRequests);
      assert.equal(requests.length, 1);
      const query = new URL(requests[0]).searchParams;
      assert.ok(query.get("startDate") <= daysAgo(3) && query.get("endDate") >= daysAgo(1));
      assert.match(summary, /^0 billion USD/);
      assert.deepEqual(firstRows, [daysAgo(1) + "01", daysAgo(3) + "1.21"]);
    }
    await panel.getByText("Verification details", { exact: true }).click();
    const receipt = await page.locator("#feed-proof p").filter({ hasText: "First seen " }).textContent();
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await series.selectOption("nyfed-overnight-rrp");
    await panel.getByText(summary, { exact: true }).waitFor();
    assert.deepEqual(await rows.allTextContents(), firstRows);
    assert.equal(await page.locator("#feed-proof p").filter({ hasText: "First seen " }).textContent(), receipt);
    await panel.getByLabel("UTC cutoff").fill(daysAgo(1));
    await panel.getByRole("button", { name: "View saved data" }).click();
    await panel.getByText("No certified value is available by this cutoff.", { exact: true }).waitFor();
    await series.selectOption("fred-rrp");
    await panel.getByText("Saved FRED history.", { exact: false }).waitFor();
    assert.equal(await refresh.isVisible(), false);
    if (!live) assert.deepEqual(await page.evaluate(() => globalThis.reverseRepoTestRequests), []);
  } finally {
    await browser.close();
  }
});

test("official corporate filings import once and reopen at the correct cutoff offline", { timeout: 60_000 }, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    async function checkReopened(latest) {
      try {
        await latest.waitFor({ timeout: 12_000 });
      } catch (error) {
        const state = await page.evaluate(async () => {
          const { readWorkspace } = await import("./workspace.js");
          const { state } = await readWorkspace("default");
          return {
            url: location.href,
            selectedPage: Array.from(document.querySelectorAll("main > section")).find((page) => !page.hidden)?.id,
            summary: document.querySelector("#filings-summary").textContent,
            status: document.querySelector("#filings-status").textContent,
            company: document.querySelector("#filings-company").value,
            picker: document.querySelector("#filings-picker").value,
            visibleRows: document.querySelectorAll("#filings-list li").length,
            storedCompanies: Object.keys(state.filings ?? {}),
            storedRows: Object.keys(state.filings?.["19617"]?.reports ?? {}).length,
          };
        }).catch((detail) => ({ error: detail.message }));
        await mkdir("dist/browser-review", { recursive: true });
        await page.screenshot({ path: "dist/browser-review/filings-reload-failed.png" });
        throw new Error(JSON.stringify({ state, errors }), { cause: error });
      }
    }
    await page.goto(url + "#sources");
    await page.getByRole("link", { name: "Open company filings" }).click();
    await page.getByRole("heading", { name: "SEC company filings", exact: true }).waitFor();
    await page.getByLabel("Company ID (CIK)").fill("19617");
    assert.equal(await page.getByRole("link", { name: "Open official company JSON" }).getAttribute("href"),
      "https://data.sec.gov/submissions/CIK0000019617.json");
    await page.getByRole("button", { name: "Open JPMorgan filing excerpt" }).click();
    await page.getByText("Saved 3 new or updated filings.", { exact: true }).waitFor();
    const latest = page.getByRole("link", { name: "10-Q filed 2026-11-03" });
    assert.ok((await latest.getAttribute("href")).endsWith("0001628280-26-069523-index.htm"));
    assert.match(await page.locator("#filings-list li").first().textContent(), /Period ended 2026-09-30/);
    await page.getByLabel("EDGAR JSON file").setInputFiles("fixtures/filings/jpm-filings-excerpt.json");
    await page.getByRole("button", { name: "Check and save filings" }).click();
    await page.getByText("Saved 0 new or updated filings.", { exact: true }).waitFor();
    await page.getByText("The browser has saved the app for offline use.").waitFor({ state: "attached" });
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await page.reload();
    await checkReopened(latest);
    await context.setOffline(true);
    await page.reload();
    await checkReopened(latest);
    await page.locator("#filings").getByRole("textbox", { name: "What was known by" }).fill("2026-11-10");
    await page.getByRole("button", { name: "Show saved filings" }).click();
    await page.getByText("No filings were available by this cutoff.", { exact: true }).waitFor();
    assert.equal(await page.locator("#filings-list li").count(), 0);
  } finally {
    await browser.close();
  }
});

test("the Fed borrowing archive works offline in an iPhone browser", { timeout: 45_000 }, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    await page.goto(url + "#sources");
    await page.getByRole("link", { name: "Open Fed borrowing archive" }).click();
    await page.getByRole("heading", { name: "Fed borrowing archive" }).waitFor();
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.getByRole("button", { name: "Add March 2023 releases" }).click();
    await page.getByText("3 releases checked and saved in this workspace.").waitFor();
    await page.getByText("USD 152,853 million", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Just before the March 16 release" }).click();
    await page.getByText("USD 4,581 million", { exact: true }).waitFor();
    await page.getByRole("button", { name: "At the March 16 release", exact: true }).click();
    await page.getByText("USD 152,853 million", { exact: true }).waitFor();
    await page.getByLabel("Use dates from").selectOption("local");
    await page.getByText("No releases in this archive were available by that time.").waitFor();
    await page.reload();
    await page.getByRole("button", { name: "At the March 16 release", exact: true }).click();
    await page.getByText("USD 152,853 million", { exact: true }).waitFor();
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Export archive" }).click(),
    ]);
    const archive = JSON.parse(await readFile(await download.path(), "utf8"));
    assert.equal(archive.releases.length, 3);
    assert.equal(archive.releases[1].usd_millions, 152853);
    await mkdir("dist/browser-review", { recursive: true });
    await page.screenshot({ path: "dist/browser-review/fed-borrowing-iphone.png", fullPage: true });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth));
  } finally {
    await browser.close();
  }
});

async function collectFunding(page) {
  await page.getByLabel("Collect from").fill(fundingSelection.from);
  await page.getByLabel("Collect through").fill(fundingSelection.through);
  await page.getByRole("button", { name: "Train liquidity models" }).click();
  await page.waitForFunction(() => {
    const status = document.querySelector("#liquidity-status");
    return status?.classList.contains("error") || status?.textContent.includes("Saved in this browser workspace.");
  }, undefined, { timeout: 18_000 });
  assert.equal(await page.locator("#liquidity-status").textContent(),
    "Funding stress map is ready. Saved in this browser workspace.");
}

test("the browser trains both US forests on official data and reopens the comparison on phones", {
  timeout: 220_000, skip: process.env.REVIEW_REPO_MODEL !== "true",
}, async () => {
  const browser = await chromium.launch();
  await mkdir("dist/browser-review", { recursive: true });
  let buffer;
  const day = "2023-03-15";
  let expected;
  let limits;
  let desktopShock;
  async function checkShock(page, name) {
    await page.getByLabel("Map view").selectOption("isolation");
    await page.getByLabel("Market date").fill("2019-09-13");
    const panel = page.locator("#liquidity-shock");
    await panel.getByText("Test a funding shock", { exact: true }).click();
    await panel.getByLabel("Apply changes to").selectOption("all_three");
    await panel.getByRole("button", { name: "Calculate shock response" }).click();
    const mapNote = page.locator("#liquidity-shock-map-note");
    await page.getByText("Map shows the combined test for United States.", { exact: true }).waitFor();
    const values = panel.locator("dd");
    assert.equal(await values.count(), 4);
    await panel.screenshot({ path: "dist/browser-review/funding-shock-" + name + ".png" });
    assert.ok(await panel.evaluate((node) => {
      if (node.scrollWidth > node.clientWidth + 1) return false;
      const context = document.createElement("canvas").getContext("2d");
      return [...node.querySelectorAll("select")].every((select) => {
        const style = getComputedStyle(select);
        context.font = style.fontWeight + " " + style.fontSize + " " + style.fontFamily;
        return context.measureText(select.selectedOptions[0].text).width + 35 <= select.clientWidth;
      });
    }), name + " must show the complete selected values");
    const [saved] = await Promise.all([
      page.waitForEvent("download"), panel.getByRole("button", { name: "Export shock check" }).click(),
    ]);
    const actual = JSON.parse(await readFile(await saved.path(), "utf8"));
    const original = JSON.parse(buffer);
    const forest = original.markets[0].isolation;
    const observed = forest.scores.find(({ day }) => day === "2019-09-13");
    assert.deepEqual(actual.observed, { score: observed.score, alert: observed.alert });
    assert.equal(actual.alert_above, forest.alert_levels[observed.fit]);
    assert.equal(actual.input_sha256, original.input_sha256);
    assert.equal(actual.changes.length, 3);
    assert.notEqual(actual.combined.score, actual.observed.score);
    if (desktopShock) assert.deepEqual(actual, desktopShock);
    else {
      desktopShock = actual;
      await writeFile("dist/browser-review/funding-shock.json", JSON.stringify(actual));
    }
    await panel.getByRole("checkbox", { name: "Show both changes on the map" }).uncheck();
    await mapNote.waitFor({ state: "hidden" });
  }
  async function checkDate(page) {
    await page.getByRole("heading", { name: "Funding stress map", exact: true }).waitFor();
    assert.equal(await page.getByLabel("Map view").inputValue(), "repo");
    await page.getByLabel("Market date").fill(day);
    const card = page.locator("#liquidity-day-results article");
    const verdict = expected.with_repo_balances_alert ? "Unusual" : "Within range";
    await card.locator("header strong").filter({ hasText: verdict }).waitFor();
    await card.getByText("Compare scores and fitting dates", { exact: true }).click();
    const values = card.getByRole("table", { name: "Matched scores" });
    assert.deepEqual(await values.locator("tbody td").allTextContents(), [
      "With balances", expected.with_repo_balances_score.toFixed(4), limits.with_repo_balances_alert_above.toFixed(4),
      "Rates and trading only", expected.rates_and_trades_score.toFixed(4), limits.rates_and_trades_alert_above.toFixed(4),
    ]);
    await card.getByText("Signals behind this score", { exact: true }).click();
    const effects = card.locator('[aria-label="Score changes by funding signal"]');
    assert.equal(await effects.locator("dd").count(), 8);
    assert.ok(await effects.evaluate((list) => [...list.querySelectorAll("dd")]
      .every((entry) => entry.getBoundingClientRect().right <= list.getBoundingClientRect().right + 1)));
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    return card;
  }
  try {
    const context = await browser.newContext({ viewport: { width: 1366, height: 930 } });
    await context.addInitScript(() => {
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => {
          if (tool.name === "beacon_test_funding_shock") window.testShockTool = tool;
        } },
      });
    });
    const page = await context.newPage();
    const errors = [];
    const series = [];
    page.on("pageerror", (error) => errors.push(error.message));
    page.on("request", (request) => {
      const source = new URL(request.url());
      if (source.hostname === "data.financialresearch.gov") series.push(source.searchParams.get("mnemonic"));
    });
    await page.goto(url);
    await page.getByRole("link", { name: "Train liquidity models", exact: true }).click();
    await page.getByRole("checkbox", { name: "Euro area", exact: true }).uncheck();
    await page.getByRole("checkbox", { name: "Compare with US repo balances", exact: true }).check();
    await page.getByLabel("Collect through").fill("2026-10-31");
    await page.getByRole("button", { name: "Train liquidity models" }).click();
    await page.waitForFunction(() => {
      const status = document.querySelector("#liquidity-status");
      return status.classList.contains("error") || status.textContent.includes("Saved in this browser workspace.");
    }, undefined, { timeout: 135_000 });
    assert.equal(await page.locator("#liquidity-status").textContent(),
      "Funding stress map is ready. Saved in this browser workspace.");
    assert.deepEqual(series.sort(), ["REPO-DVP_OV_G30-P", "REPO-DVP_OV_OO-P"]);
    const [download] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Export result", exact: true }).click(),
    ]);
    buffer = await readFile(await download.path());
    const result = JSON.parse(buffer);
    const review = result.markets[0].repo_comparison;
    assert.equal(review.features.length, 8);
    assert.ok(review.scores.length > 1000);
    expected = review.scores.find(({ days }) => days.at(-1) === day);
    assert.ok(expected);
    limits = review.fits[expected.fit];
    await page.getByLabel("Market date").fill("2019-09-17");
    await page.locator("#liquidity-day-results").getByText("No score", { exact: true }).waitFor();
    await checkDate(page);
    await page.screenshot({ path: "dist/browser-review/repo-model-desktop.png", fullPage: true });
    await checkShock(page, "desktop");
    const assisted = await page.evaluate(async () => {
      const result = await window.testShockTool.execute({
        market: "us", day: "2019-09-13", widening_bps: 25, volume_drop_percent: 30, all_three: true,
      });
      return JSON.parse(result.content[0].text);
    });
    assert.deepEqual(assisted, desktopShock);
    assert.deepEqual(errors, []);
    await writeFile("dist/browser-review/repo-model-report.json", buffer);
  } finally {
    await browser.close();
  }
  for (const [engine, phone, file] of [[webkit, "iPhone 15", "iphone"], [chromium, "Pixel 7", "android"]]) {
    const mobile = await engine.launch();
    try {
      const context = await mobile.newContext(devices[phone]);
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      await page.goto(url + "#training");
      await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
      await context.setOffline(true);
      await page.getByText("Open a saved funding report", { exact: true }).click();
      await page.locator("#liquidity-file").setInputFiles({ name: "funding.json", mimeType: "application/json", buffer });
      await page.getByRole("status").filter({ hasText: "Verified. The report reproduced on this device." }).waitFor();
      await page.reload({ waitUntil: "domcontentloaded" });
      let card;
      try {
        await page.waitForFunction(() => navigator.serviceWorker.controller?.state === "activated");
        await page.waitForFunction(() => document.getElementById("liquidity-status").classList.contains("error")
          || !document.getElementById("liquidity-result").hidden);
        const reopened = page.locator("#liquidity-status");
        assert.equal(await reopened.evaluate((node) => node.classList.contains("error")), false,
          phone + " offline reopen said " + await reopened.textContent());
        card = await checkDate(page);
      } catch (error) {
        await page.screenshot({ path: "dist/browser-review/funding-reload-failed-" + file + ".png", fullPage: true });
        console.log(phone, "offline funding reopen", await page.locator("#liquidity-status").textContent().catch(() => ""),
          errors);
        throw error;
      }
      await card.screenshot({ path: "dist/browser-review/repo-model-" + file + ".png" });
      await checkShock(page, file);
      assert.deepEqual(errors, []);
    } finally {
      await mobile.close();
    }
  }
});

test("a failed funding source can be retried without downloading completed batches again", { timeout: 45_000 }, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const wasm = await import("../../dist/site/pkg/beacon_wasm.js");
    wasm.initSync({ module: await readFile("dist/site/pkg/beacon_wasm_bg.wasm") });
    const plan = JSON.parse(wasm.dispatch(JSON.stringify({ action: "liquidity_plan", selection: fundingSelection })));
    const fixtures = Object.fromEntries(plan.map(({ url }) => [new URL(url).href, providerFixture(new URL(url))]));
    await context.addInitScript((responses) => {
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => {
          if (tool.name === "beacon_fit_funding") window.testFitFunding = tool;
        } },
      });
      const request = globalThis.fetch.bind(globalThis);
      globalThis.fundingFixtureRequests = [];
      globalThis.fundingPolicyAvailable = false;
      globalThis.fetch = (resource, options) => {
        const endpoint = new URL(resource, location.href);
        if (!["markets.newyorkfed.org", "data-api.ecb.europa.eu"].includes(endpoint.hostname))
          return request(resource, options);
        const fixture = responses[endpoint.href];
        if (!fixture) throw new Error("Unexpected funding fixture request " + endpoint.pathname);
        globalThis.fundingFixtureRequests.push(endpoint.href);
        if (endpoint.pathname.includes("/FM/") && !globalThis.fundingPolicyAvailable)
          return Promise.resolve(new Response(null, { status: 503 }));
        return Promise.resolve(new Response(fixture.body, { headers: { "Content-Type": fixture.contentType } }));
      };
    }, fixtures);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#liquidity");
    await page.getByLabel("Collect from").fill(fundingSelection.from);
    await page.getByLabel("Collect through").fill(fundingSelection.through);
    await page.getByRole("button", { name: "Train liquidity models" }).click();
    const requested = () => page.evaluate(() => globalThis.fundingFixtureRequests.slice());
    const retry = page.getByRole("button", { name: "Retry missing data" });
    try {
      await retry.waitFor({ timeout: 12_000 });
    } catch (error) {
      throw new Error(JSON.stringify({
        status: await page.locator("#liquidity-status").textContent(),
        requests: (await requested()).length, errors,
      }), { cause: error });
    }
    await page.getByText("Ready to train · United States", { exact: true }).waitFor();
    assert.equal(await page.locator("#liquidity-result").isVisible(), false);
    const before = await requested();
    assert.equal(new Set(before).size, before.length);
    const failed = before.find((request) => request.includes("/FM/"));
    assert.ok(failed);
    await page.getByText("Source issues", { exact: true }).click();
    await page.locator("#liquidity-source-issues").getByText("503", { exact: false }).waitFor();
    await mkdir("dist/browser-review", { recursive: true });
    await page.locator("#liquidity-form").screenshot({ path: "dist/browser-review/funding-recovery-iphone.png" });
    await page.waitForFunction(() => navigator.serviceWorker?.controller);
    await context.setOffline(true);
    await page.getByRole("button", { name: "Train available markets" }).click();
    await page.getByText("Funding stress map for the available markets is ready. Saved in this browser workspace.", { exact: true }).waitFor();
    const scope = page.locator("#liquidity-scope");
    await page.getByText("Used in this report · United States. Requested markets · United States, Euro area.", { exact: true }).waitFor();
    assert.deepEqual(await requested(), before);
    assert.ok(await page.getByRole("checkbox", { name: "Euro area", exact: true }).isChecked());
    async function exportedReport() {
      const [file] = await Promise.all([
        page.waitForEvent("download"), page.getByRole("button", { name: "Export result", exact: true }).click(),
      ]);
      return JSON.parse(await readFile(await file.path(), "utf8"));
    }
    const partial = await exportedReport();
    assert.deepEqual(partial.input.selection.markets, ["us"]);
    assert.deepEqual(partial.input.requested_coverage, {
      markets: ["us", "euro_area"], include_us_repo_balances: false,
    });
    assert.ok(partial.markets[0].isolation.scores.length > 100);
    await writeFile("dist/browser-review/funding-partial-report.json", JSON.stringify(partial));

    await context.setOffline(false);
    await page.evaluate(() => { globalThis.fundingPolicyAvailable = true; });
    await retry.click();
    await page.getByText("Funding stress map is ready. Saved in this browser workspace.", { exact: true }).waitFor();
    const repeated = (await requested()).slice(before.length);
    assert.equal(repeated.filter((request) => request === failed).length, 1);
    assert.ok(repeated.every((request) => request.includes("data-api.ecb.europa.eu")));
    assert.ok(repeated.every((request) => request === failed || !before.includes(request)));
    const complete = await exportedReport();
    assert.deepEqual(complete.input.selection.markets, fundingSelection.markets);
    assert.equal(complete.input.requested_coverage, undefined);
    assert.deepEqual(complete.input.batches.filter(({ part }) => part.source.startsWith("us_")), partial.input.batches);
    assert.equal(await scope.isVisible(), false);
    await page.evaluate(() => { globalThis.fundingPolicyAvailable = false; });
    await page.waitForFunction(() => Boolean(window.testFitFunding));
    const call = (use_available_markets) => page.evaluate(async (args) => {
      const reply = await window.testFitFunding.execute(args);
      return JSON.parse(reply.content[0].text);
    }, { ...fundingSelection, use_available_markets });
    await assert.rejects(call(false), /Some funding requests are unavailable/);
    const assistantResult = await call(true);
    assert.deepEqual(assistantResult.selection.markets, ["us"]);
    assert.deepEqual(assistantResult.requested_coverage, partial.input.requested_coverage);
    assert.match(assistantResult.source_issues.join(" "), /503/);
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

test("missing funding signals keep the forest view selected and show its coverage gap", { timeout: 30_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext(devices["Pixel 7"]);
    await mockFunding(context, [], (endpoint) => {
      const fixture = providerFixture(endpoint);
      if (endpoint.pathname.includes("/unsecured/")) {
        const { refRates } = JSON.parse(fixture.body);
        fixture.body = JSON.stringify({
          refRates: refRates.filter(({ effectiveDate }) => new Date(effectiveDate).getUTCDay() !== 1),
        });
      }
      return fixture;
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#liquidity");
    await page.getByRole("checkbox", { name: "Euro area", exact: true }).uncheck();
    await page.getByLabel("Collect from").fill(fundingSelection.from);
    await page.getByLabel("Collect through").fill(fundingSelection.through);
    await page.getByRole("button", { name: "Train liquidity models" }).click();
    await page.getByText("No forest scores. Start earlier or review missing funding signals. Saved in this browser workspace.", { exact: true }).waitFor();
    await page.getByRole("list", { name: "Training coverage" }).getByText("No forest scores.", { exact: false }).waitFor();
    const view = page.getByLabel("Map view");
    assert.equal(await view.inputValue(), "isolation");
    assert.equal(await view.locator('[value="daily"]').isEnabled(), true);
    assert.equal(await page.locator("#liquidity-shock").isVisible(), false);
    await page.waitForFunction(() => navigator.serviceWorker?.controller);
    await context.setOffline(true);
    await page.reload();
    await page.getByText("No forest scores. Start earlier or check for missing funding signals in the data coverage below.", { exact: true }).waitFor();
    assert.equal(await view.inputValue(), "isolation");
    await mkdir("dist/browser-review", { recursive: true });
    await page.getByRole("list", { name: "Training coverage" }).screenshot({ path: "dist/browser-review/funding-insufficient-android.png" });
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

test("liquidity collects both markets, trains in WebAssembly and reopens the map offline", { timeout: 45_000 }, async () => {
  const browser = await chromium.launch();
  await mkdir("dist/browser-review", { recursive: true });
  try {
    const context = await browser.newContext({ viewport: { width: 1380, height: 970 } });
    const requests = [];
    await mockFunding(context, requests);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url);
    await page.getByRole("link", { name: "Train liquidity models", exact: true }).click();
    await page.getByRole("heading", { name: "Liquidity stress", exact: true }).waitFor();
    assert.equal(requests.length, 0);
    await collectFunding(page);
    assert.equal(requests.length, 14);
    assert.equal(new Set(requests.map(({ pathname }) => pathname)).size, 4);
    assert.equal(await page.locator("#liquidity-view").inputValue(), "isolation");
    await page.locator("#liquidity-view").selectOption("daily");
    await page.getByLabel("Market date").fill(stressDay);
    const cards = page.locator("#liquidity-day-results article");
    await cards.nth(0).getByText("Unusual", { exact: true }).waitFor();
    await cards.nth(1).getByText("Within range", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Next observed date" }).click();
    await cards.nth(0).getByText("Required observations missing.").waitFor();
    await page.getByRole("button", { name: "Next observed date" }).click();
    await cards.nth(1).getByText("ECB contingency calculation.").waitFor();
    await page.getByLabel("Market date").fill(stressDay);
    const [exported] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Export result" }).click(),
    ]);
    const fit = JSON.parse(await readFile(await exported.path(), "utf8"));
    assert.equal(fit.recipe, "funding-models-3.0.0");
    assert.equal(fit.input.batches.length, 14);
    assert.equal(fit.markets[0].features.length, 6);
    assert.equal(fit.markets[1].features.length, 5);
    const summary = page.getByRole("list", { name: "Training coverage" });
    assert.equal(await summary.locator("li").count(), fit.markets.length);
    for (const market of fit.markets) {
      const label = market.market === "us" ? "United States" : "Euro area";
      assert.equal(await summary.locator("li").filter({ hasText: label }).textContent(),
        label + " · " + market.features.length + " signals over three sessions · " + market.isolation.alert_levels.length
        + " fits with " + market.isolation.trees + " trees each · " + market.isolation.scores.length.toLocaleString("en-US") + " later sessions scored");
      assert.ok(market.sessions.length > 100);
      assert.ok(market.fits.every((entry) =>
        entry.training_through < entry.calibration_from && entry.calibration_through < entry.first_score));
      assert.ok(market.patterns.scores.length > 100);
      assert.equal(market.isolation.scores.length, market.patterns.scores.length);
      assert.equal(market.isolation.recipe, "funding-isolation-forest-1.0.0");
      assert.ok(market.patterns.scores.every(({ days, fit }) => days[0] > market.patterns.fits[fit].calibration_through));
    }
    await page.getByText("Data coverage, fitting dates and checksums", { exact: true }).click();
    const fits = page.getByRole("region", { name: "Isolation forest fitting periods" }).locator("tbody tr");
    assert.equal(await fits.count(), fit.markets.reduce((total, market) => total + market.isolation.alert_levels.length, 0));
    const firstFit = fit.markets[0].patterns.fits[0];
    const firstChecks = fit.markets[0].isolation.scores.filter(({ fit }) => fit === 0);
    assert.deepEqual(await fits.first().locator("td").allTextContents(), [
      "United States",
      firstFit.training_patterns + " · " + firstFit.training_from + " to " + firstFit.training_through,
      firstFit.calibration_patterns + " · " + firstFit.calibration_from + " to " + firstFit.calibration_through,
      firstChecks.length + " · " + firstChecks[0].day + " to " + firstChecks.at(-1).day,
      fit.markets[0].isolation.alert_levels[0].toFixed(4),
    ]);
    await page.getByText("Data coverage, fitting dates and checksums", { exact: true }).click();
    await cards.nth(0).getByText("Show closest earlier sessions", { exact: true }).click();
    const neighbors = cards.nth(0).getByRole("table", { name: "Closest earlier trading sessions" });
    await neighbors.waitFor();
    assert.equal(await neighbors.locator("tbody tr").count(), 8);
    await cards.nth(0).getByText("Matched 6 funding signals.", { exact: false }).waitFor();
    await page.screenshot({ path: "dist/browser-review/liquidity-desktop.png", fullPage: true });
    await page.getByLabel("Map view").selectOption("pattern");
    await cards.nth(0).getByText("Sessions used · 2023-03-13, 2023-03-14, 2023-03-15").waitFor();
    await cards.nth(0).getByText("Unusual", { exact: true }).waitFor();
    await page.getByLabel("Market date").fill("2023-03-17");
    await cards.nth(0).getByText("No score", { exact: true }).waitFor();
    await page.getByLabel("Market date").fill(stressDay);
    await page.screenshot({ path: "dist/browser-review/liquidity-patterns.png", fullPage: true });
    await page.getByLabel("Map view").selectOption("isolation");
    await cards.nth(0).getByText("Unusualness score", { exact: true }).waitFor();
    await cards.nth(0).getByText("Signals behind this score", { exact: true }).click();
    const effects = cards.nth(0).locator('[aria-label="Score changes by funding signal"]');
    assert.equal(await effects.locator("dd").count(), 6);
    await cards.nth(0).getByText("How this score was checked", { exact: true }).click();
    await cards.nth(0).locator('[aria-label="Matching results on the same date"]').waitFor();
    await page.screenshot({ path: "dist/browser-review/liquidity-isolation.png", fullPage: true });
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await page.getByRole("heading", { name: "Funding stress map" }).waitFor();
    assert.equal(await summary.locator("li").count(), fit.markets.length);
    assert.equal(await page.locator("#liquidity-view").inputValue(), "isolation");
    assert.equal(await page.getByLabel("Collect through").inputValue(), fundingSelection.through);
    await page.getByLabel("Market date").fill(stressDay);
    const savedScore = fit.markets[0].isolation.scores.find(({ day }) => day === stressDay);
    assert.ok(savedScore, "Expected a saved forest score on the selected date");
    await cards.nth(0).locator("header").getByText(savedScore.alert ? "Unusual" : "Within range", { exact: true }).waitFor();
    await page.getByLabel("Map view").selectOption("pattern");
    await cards.nth(0).getByText("Sessions used · 2023-03-13, 2023-03-14, 2023-03-15").waitFor();
    await page.getByLabel("Map view").selectOption("isolation");
    await cards.nth(0).getByText("Unusualness score", { exact: true }).waitFor();
    assert.equal(requests.length, 14);
    await page.getByText("Open a saved funding report", { exact: true }).click();
    await page.getByLabel("Funding report (JSON)").setInputFiles({
      name: "funding-report.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(fit)),
    });
    await page.getByText("Verified. The report reproduced on this device.").waitFor();
    await page.goto(url + "#fed-borrowing");
    await page.getByRole("button", { name: "Add 2018–2026 release history" }).click();
    await page.waitForFunction(() => /\d+ releases checked and saved in this workspace/.test(
      document.querySelector("#fed-status").textContent));
    await page.goto(url + "#weekly-funding");
    await page.getByRole("button", { name: "Compare weekly methods" }).click();
    await page.getByText("Weekly comparison checked and saved in this workspace.").waitFor();
    await page.getByRole("table", { name: "Weekly scores" }).waitFor();
    assert.equal(await page.locator("#weekly-week option").count() > 10, true);
    const [weeklyExport] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Export weekly report" }).click(),
    ]);
    const weekly = JSON.parse(await readFile(await weeklyExport.path(), "utf8"));
    assert.equal(weekly.recipe, "us-weekly-funding-1.0.0");
    assert.ok(weekly.weeks.every((week) => week.scores.length === 4 && week.borrowing.public_by <= week.checked_at));
    assert.ok(weekly.periods[0].eligible >= 100);
    await page.reload();
    await page.getByRole("table", { name: "Weekly scores" }).waitFor();
    await page.screenshot({ path: "dist/browser-review/weekly-funding.png", fullPage: true });
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

for (const [phone, engine] of [["iPhone 15", webkit], ["Pixel 7", chromium]]) {
  test(phone + " can collect, train and inspect a funding alert", { timeout: 45_000 }, async () => {
    const browser = await engine.launch();
    await mkdir("dist/browser-review", { recursive: true });
    try {
      const context = await browser.newContext({ ...devices[phone], serviceWorkers: "block" });
      await mockFunding(context, []);
      const page = await context.newPage();
      page.setDefaultTimeout(10_000);
      await page.goto(url + (engine === webkit ? "#liquidity" : "#training"));
      await page.getByRole("heading", { name: "Liquidity stress", exact: true }).waitFor();
      await collectFunding(page);
      assert.equal(await page.locator("#liquidity-view").inputValue(), "isolation");
      assert.equal(await page.getByRole("list", { name: "Training coverage" }).locator("li").count(), 2);
      await page.locator("#liquidity-view").selectOption("daily");
      await page.getByLabel("Market date").fill(stressDay);
      await page.locator("#liquidity-day-results article").first().getByText("Unusual", { exact: true }).waitFor();
      await page.getByLabel("Map view").selectOption("pattern");
      await page.locator("#liquidity-day-results article").first().getByText("Unusual", { exact: true }).waitFor();
      await page.getByLabel("Map view").selectOption("isolation");
      const card = page.locator("#liquidity-day-results article").first();
      await card.getByText("Signals behind this score", { exact: true }).click();
      const effects = card.locator('[aria-label="Score changes by funding signal"]');
      assert.equal(await effects.locator("dd").count(), 6);
      assert.ok(await effects.evaluate((list) => Array.from(list.querySelectorAll("dd"))
        .every((value) => value.getBoundingClientRect().right <= list.getBoundingClientRect().right)));
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      await page.screenshot({ path: "dist/browser-review/liquidity-" + phone.split(" ")[0].toLowerCase() + ".png", fullPage: true });
    } finally {
      await browser.close();
    }
  });
}

test("the browser sends only deliberate tasks to the local companion and displays receipts", { timeout: 45_000 }, async () => {
  const code = "c".repeat(64);
  const calls = [];
  const faults = [];
  const companion = createServer(async (request, reply) => {
    const headers = {
      "Access-Control-Allow-Origin": origin,
      "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
      "Access-Control-Allow-Headers": "Authorization, Content-Type",
      "Content-Type": "application/json",
    };
    if (request.method === "OPTIONS") {
      reply.writeHead(204, headers).end();
      return;
    }
    try {
      assert.equal(request.headers.origin, origin);
      assert.equal(request.headers.authorization, "Bearer " + code);
      assert.equal(request.headers.cookie, undefined);
      assert.equal(request.headers.referer, undefined);
      calls.push(request.method + " " + request.url);
      if (request.method === "GET" && request.url === "/status") {
        reply.writeHead(200, headers).end(JSON.stringify({
          version: 1, assistant: "Codex", tools: ["run_clearing"], workspace: false, fitting_files: false,
        }));
        return;
      }
      assert.equal(request.headers["content-type"], "application/json");
      const chunks = [];
      for await (const chunk of request) chunks.push(chunk);
      assert.deepEqual(JSON.parse(Buffer.concat(chunks)), {
        task: "Run the March 2023 study with outside cash in France set to zero.",
      });
      reply.writeHead(200, headers).end(JSON.stringify({
        answer: "Eight banking systems fall short in this scenario.",
        calls: [{ tool: "run_clearing", completed: true, result: { institutions_in_default: 8 } }],
        limited: false,
      }));
    } catch (error) {
      faults.push(error);
      reply.writeHead(400, headers).end(JSON.stringify({ error: error.message }));
    }
  });
  await new Promise((ready) => companion.listen(0, "127.0.0.1", ready));
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const page = await context.newPage();
    await page.goto(url + "#connections");
    await page.locator("#companion-pane > summary").click();
    const address = page.getByLabel("Companion address");
    const token = page.getByLabel("Connection code");
    const connect = page.getByRole("button", { name: "Connect to Codex" });
    await address.fill("https://example.org:12345");
    await token.fill(code);
    await connect.click();
    await page.getByText("Enter the local address printed by the companion.").waitFor();
    assert.deepEqual(calls, []);
    await address.fill("http://127.0.0.1:" + companion.address().port);
    await token.fill(code);
    assert.deepEqual(calls, []);
    await connect.click();
    await page.getByText("Codex connected. It can use the built-in data.").waitFor();
    assert.equal(await token.inputValue(), "");
    assert.deepEqual(calls, ["GET /status"]);
    await page.getByRole("button", { name: "Use the March 2023 study", exact: true }).click();
    await page.getByRole("button", { name: "Run with Codex" }).click();
    await page.getByText("Codex finished and returned BEACON tool results.").waitFor();
    await page.getByText("Eight banking systems fall short in this scenario.").waitFor();
    await page.getByText("BEACON tool results", { exact: true }).click();
    await page.locator("#companion-output").filter({ hasText: '"institutions_in_default": 8' }).waitFor();
    const [output] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: "Save Codex result JSON" }).click(),
    ]);
    assert.equal(output.suggestedFilename(), "beacon-codex-result.json");
    await page.getByRole("button", { name: "Disconnect Codex" }).click();
    assert.equal(await page.locator("#companion-result").isVisible(), false);
    assert.deepEqual(calls, ["GET /status", "POST /run"]);
    assert.deepEqual(faults, []);
  } finally {
    await browser.close();
    companion.closeAllConnections();
    await new Promise((done) => companion.close(done));
  }
});

async function importDataset(page) {
  await page.getByRole("link", { name: "Import data" }).click();
  for (const [input, file] of datasetFiles) {
    await page.locator("#" + input).setInputFiles("examples/bis-march-2023/" + file);
  }
  await page.getByRole("button", { name: "Check and import" }).click();
  await page.getByText(/Checked and saved 1 observation and 1 network version/).waitFor();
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
    await page.locator("#selected-study").filter({ hasText: "Calculated on this device in 61 steps" }).waitFor();
    await page.getByText("unpaid · 8 of 10 systems fell short", { exact: true }).waitFor();
    assert.equal(await page.locator("#study-table tbody tr").count(), 10);
    const [names, assisted] = await page.evaluate(async () => {
      const tools = window.testPublicTools;
      const reply = await tools.beacon_run_march_2023_study.execute({ scenario: "france_funding_freeze" });
      return [Object.keys(tools).sort(), JSON.parse(reply.content[0].text)];
    });
    assert.deepEqual(names, ["beacon_calculate_scenario", "beacon_fit_forecast_study", "beacon_fit_funding", "beacon_fit_monthly_forecast", "beacon_inspect_monitoring", "beacon_preview_source", "beacon_read_model_cards", "beacon_run_march_2023_study", "beacon_test_funding_shock", "beacon_verify_scenario"]);
    assert.equal(assisted.result.institutions.filter((row) => row.defaulted).length, 8);
    const history = await readFile("fixtures/fire-sale/calibration.json", "utf8");
    const fitted = await page.evaluate(async (input_json) => {
      const reply = await window.testPublicTools.beacon_calculate_scenario.execute({ method: "price_fit", input_json });
      return JSON.parse(reply.content[0].text);
    }, history);
    assert.equal(fitted.later_events, 2);
    assert.equal(fitted.verification.usable, true);
    const eba = await readFile("examples/eba-june-2025/portfolio-case.json", "utf8");
    const overlap = await page.evaluate(async (input_json) => {
      const reply = await window.testPublicTools.beacon_calculate_scenario.execute({ method: "portfolio_overlap", input_json });
      return JSON.parse(reply.content[0].text);
    }, eba);
    assert.equal(overlap.observed_on, "2025-06-30");
    assert.equal(overlap.quality.missing_positions, 7);
    assert.equal(overlap.focus.instrument, "FR");
    assert.equal(overlap.input_checksum, "a6408d162b801d4ce7e31673ab93bcd3de97415e26c29a8d0cb96d736118bbb9");
    const funding = await page.evaluate(async () => {
      const reply = await window.testPublicTools.beacon_fit_funding.execute({
        from: "2018-04-23", through: "2022-12-31", markets: ["united_kingdom"], day: "2022-09-28",
      });
      return JSON.parse(reply.content[0].text);
    });
    assert.equal(funding.markets[0].market, "united_kingdom");
    assert.equal(funding.markets[0].funding_signals, 5);
    assert.ok(funding.markets[0].source_fields > 5_000);
    assert.ok(funding.markets[0].matched_later_sessions > 500);
    assert.equal(funding.markets[0].daily.signals.length, 5);
    assert.equal(funding.markets[0].isolation.day, "2022-09-28");
    assert.ok(funding.receipts[0].published_copy.retrieved_at);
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
    await page.locator("#study-map > summary").click();
    await page.getByText("60 links shown · 90 of 90 have both locations.", { exact: true }).waitFor();
    await page.getByLabel("Banking system").selectOption("FR");
    await page.getByText("18 links shown · 90 of 90 have both locations.", { exact: true }).waitFor();
    await importDataset(page);
    await page.locator("#cutoff").fill("2023-03-31");
    await page.getByRole("button", { name: "Inspect data" }).click();
    await page.locator("#data-status").filter({ hasText: /No certified payment network was available/ }).waitFor();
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

test("provider checks and certified alerts survive a later outage and restart", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    await context.addInitScript(() => {
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => {
          if (tool.name === "beacon_inspect_monitoring") window.testMonitoringTool = tool;
        } },
      });
    });
    let requests = 0;
    let unavailable = false;
    await context.route(/^https:\/\/markets\.newyorkfed\.org\/api\/rates\/secured\/sofr\/search\.json\?/, async (route) => {
      requests++;
      if (unavailable) {
        await route.fulfill({ status: 503, body: "", headers: { "Access-Control-Allow-Origin": origin } });
        return;
      }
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
    assert.match(await page.locator("#feed-status").innerText(), /1 new or revised observations/);
    assert.match(await page.locator("#feed-summary").innerText(), /^3\.13 %/);
    await page.getByText("Alert history", { exact: true }).click();
    await page.locator("#feed-alerts summary").first().waitFor();
    const alert = await page.locator("#feed-alerts summary").first().innerText();
    assert.ok(alert.startsWith("3.13 %"));
    const receipt = (known_by) => page.evaluate(async (cutoff) => {
      const reply = await window.testMonitoringTool.execute({ id: "nyfed-sofr", known_by: cutoff });
      return JSON.parse(reply.content[0].text);
    }, known_by);
    const checked = await receipt("2099-01-01");
    const first = checked.latest_refresh.finished_at;
    const before = await receipt(first);
    assert.equal(before.provider_check_count, 1);
    assert.equal(before.recent_provider_checks[0].receipt.inserted, 1);

    const refresh = page.getByRole("button", { name: "Refresh from source" });
    await refresh.click();
    await page.locator("#feed-status").filter({ hasText: "0 new or revised observations." }).waitFor();
    unavailable = true;
    await refresh.click();
    await page.locator("#feed-status").filter({ hasText: "503" }).waitFor();
    assert.equal(requests, 3);
    await page.reload();
    await page.getByLabel("Series", { exact: true }).selectOption("nyfed-sofr");
    await page.locator("#feed-summary").filter({ hasText: "3.13 %" }).waitFor();
    const timeline = page.locator("#feed-check-history");
    await page.getByText("Provider checks", { exact: true }).click();
    await timeline.getByText(/^Unavailable ·/).waitFor();
    assert.equal(await timeline.locator("summary").count(), 3);
    await timeline.getByText(/^Verified ·/).first().click();
    await timeline.getByText("0 new or revised observations.").waitFor();

    const form = page.locator("#feed-form");
    await form.getByLabel("UTC cutoff").fill(first);
    await form.getByRole("button", { name: "View saved data" }).click();
    await timeline.getByText(/^Unavailable ·/).waitFor({ state: "detached" });
    assert.equal(await timeline.locator("summary").count(), 1);
    assert.deepEqual(await receipt(first), before);
    assert.equal(requests, 3, "Reopening should only read the certified cached values.");
  } finally {
    await browser.close();
  }
});

test("ECB supervision preserves revisions and refuses a wrong group on Android", { timeout: 45_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ ...devices["Pixel 7"], serviceWorkers: "block" });
    const original = await readFile("fixtures/monitoring/ecb-supervision.csv", "utf8");
    let csv = original;
    await context.route("https://data-api.ecb.europa.eu/service/data/SUP/**", (route) => route.fulfill({
      body: csv, contentType: "text/csv", headers: { "Access-Control-Allow-Origin": origin },
    }));
    const page = await context.newPage();
    await page.goto(url + "#monitoring");
    await page.getByLabel("Series", { exact: true }).selectOption("ecb-bank-lcr");
    await page.getByRole("heading", { name: "ECB bank liquidity coverage", exact: true }).waitFor();
    const refresh = page.getByRole("button", { name: "Refresh from source" });
    const status = page.locator("#feed-status");
    const june = page.locator("#feed-observations tr").filter({ hasText: "2025-06-30" });
    await refresh.click();
    await status.filter({ hasText: /^2 new or revised observations\.$/ }).waitFor();
    await june.getByRole("cell", { name: "Unavailable", exact: true }).waitFor();
    const firstSeen = await page.evaluate(() => new Date().toISOString());
    csv = original.replace("2025-Q2,,M", "2025-Q2,146.5,A");
    await refresh.click();
    await status.filter({ hasText: /^1 new or revised observations\.$/ }).waitFor();
    await june.getByRole("cell", { name: "146.5", exact: true }).waitFor();
    await june.getByRole("cell", { name: "2", exact: true }).waitFor();
    csv = csv.replaceAll(",SII,", ",LSI,");
    await refresh.click();
    await status.filter({ hasText: /different supervisory series or reporting group/ }).waitFor();
    await june.getByRole("cell", { name: "146.5", exact: true }).waitFor();
    await page.locator("#feed-cutoff").fill(firstSeen);
    await page.getByRole("button", { name: "View saved data" }).click();
    await june.getByRole("cell", { name: "Unavailable", exact: true }).waitFor();
    await june.getByRole("cell", { name: "1", exact: true }).waitFor();
    const timeline = page.locator("#feed-check-history");
    await page.getByText("Provider checks", { exact: true }).click();
    await timeline.getByText(/^Verified ·/).click();
    await timeline.getByText("2 reported periods · 1 without values", { exact: true }).waitFor();
    assert.equal(await timeline.locator("summary").count(), 1);
    assert.ok(await timeline.evaluate((panel) => panel.scrollWidth <= panel.clientWidth + 1));
    await mkdir("dist/browser-review", { recursive: true });
    await timeline.screenshot({ path: "dist/browser-review/provider-checks-android.png" });
  } finally {
    await browser.close();
  }
});

test("ECB supervision collects all three official histories and reopens offline on iPhone", {
  timeout: 75_000, skip: process.env.REVIEW_ECB_SUPERVISION !== "true",
}, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const feeds = [
      ["ecb-bank-lcr", "ECB bank liquidity coverage", "I3017", "154.91"],
      ["ecb-bank-cet1", "ECB bank core capital", "I4008", "16"],
      ["ecb-bank-npl", "ECB bank problem loans", "I7005", "2.17"],
    ];
    await page.goto(url + "#sources");
    await page.locator("#sources-filter").fill("ECB bank");
    const cards = page.locator("#sources-official li");
    for (const [, title] of feeds) await cards.getByRole("heading", { name: title, exact: true }).waitFor();
    await cards.filter({ hasText: feeds[0][1] }).getByRole("button", { name: "Open series" }).click();
    await page.waitForURL("**/#monitoring");
    const monitor = page.locator("#monitoring");
    const selection = monitor.locator("#feed-select");
    const june = page.locator("#feed-observations tr").filter({ hasText: "2026-06-30" });
    await monitor.getByRole("heading", { name: feeds[0][1], exact: true }).waitFor();
    assert.equal(await selection.inputValue(), feeds[0][0]);
    for (const [id, title, metric, value] of feeds) {
      if (await selection.inputValue() !== id) await selection.selectOption(id);
      await page.getByRole("heading", { name: title, exact: true }).waitFor();
      const [response] = await Promise.all([
        page.waitForResponse((reply) => reply.url().includes("/service/data/SUP/") && reply.url().includes("." + metric + ".")),
        page.getByRole("button", { name: "Refresh from source" }).click(),
      ]);
      assert.ok(response.ok(), "ECB " + metric + " HTTP " + response.status());
      await june.getByRole("cell", { name: value, exact: true }).waitFor();
      assert.match(await page.locator("#feed-description").innerText(), /directly supervised by the ECB/);
    }
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    for (const [id, title, , value] of [...feeds].reverse()) {
      await selection.selectOption(id);
      await page.getByRole("heading", { name: title, exact: true }).waitFor();
      await june.getByRole("cell", { name: value, exact: true }).waitFor();
    }
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth), true);
    await page.getByRole("heading", { name: feeds[0][1], exact: true }).scrollIntoViewIfNeeded();
    await mkdir("dist/browser-review", { recursive: true });
    await page.screenshot({ path: "dist/browser-review/ecb-supervision-iphone.png" });
    await monitor.locator("#feed-cutoff").fill("2026-06-30");
    await page.getByRole("button", { name: "View saved data" }).click();
    await page.getByText("No certified value is available by this cutoff.", { exact: true }).waitFor();
    assert.equal(await page.locator("#feed-observations tbody tr").count(), 0);
  } finally {
    await browser.close();
  }
});

for (const [phone, engine] of [["iPhone 15", webkit], ["Pixel 7", chromium]]) {
  test(phone + " follows all four official repo histories and opens them offline", {
    timeout: 85_000, skip: process.env.REVIEW_OFR_REPO !== "true",
  }, async () => {
    const browser = await engine.launch();
    try {
      const context = await browser.newContext(devices[phone]);
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      const feeds = [
        ["ofr-repo-overnight-open", "US overnight and open repo (preliminary)", "REPO-DVP_OV_OO-P"],
        ["ofr-repo-over-30d", "US repo over 30 days (preliminary)", "REPO-DVP_OV_G30-P"],
        ["ofr-repo-overnight-open-final", "US overnight and open repo (final)", "REPO-DVP_OV_OO-F"],
        ["ofr-repo-over-30d-final", "US repo over 30 days (final)", "REPO-DVP_OV_G30-F"],
      ];
      await page.goto(url + "#sources");
      await page.locator("#sources-filter").fill("OFR");
      const cards = page.locator("#sources-official li");
      for (const [, title] of feeds) await cards.getByRole("heading", { name: title, exact: true }).waitFor();
      const [firstId, firstTitle] = feeds[0];
      await cards.filter({ has: page.getByRole("heading", { name: firstTitle, exact: true }) })
        .getByRole("button", { name: "Open series" }).click();
      await page.waitForURL("**/#monitoring");
      const monitor = page.locator("#monitoring");
      const selection = monitor.locator("#feed-select");
      const status = monitor.locator("#feed-status");
      const observations = monitor.locator("#feed-observations tbody tr");
      await monitor.getByRole("heading", { name: firstTitle, exact: true }).waitFor();
      assert.equal(await selection.inputValue(), firstId);

      const latest = new Map();
      async function checkVisible(id, title) {
        if (await selection.inputValue() !== id) await selection.selectOption(id);
        await monitor.getByRole("heading", { name: title, exact: true }).waitFor();
        const [date, amount] = latest.get(id);
        const row = observations.filter({ has: page.getByRole("cell", { name: date, exact: true }) });
        await row.waitFor();
        assert.ok(Math.abs(Number(await row.locator("td").nth(1).textContent()) - amount / 1e9) <= 1e-9);
        const displayed = new Intl.NumberFormat("en-US", { maximumFractionDigits: 3 }).format(amount / 1e9);
        assert.ok((await monitor.locator("#feed-summary").textContent()).startsWith(displayed + " billion USD · " + date));
        assert.match(await selection.locator("option:checked").textContent(),
          id.endsWith("-final") ? /^Final · / : /^Preliminary · /);
      }

      for (const [id, title, mnemonic] of feeds) {
        if (await selection.inputValue() !== id) await selection.selectOption(id);
        await monitor.getByRole("heading", { name: title, exact: true }).waitFor();
        const [reply] = await Promise.all([
          page.waitForResponse((response) => {
            const address = new URL(response.url());
            return address.origin === "https://data.financialresearch.gov" && address.searchParams.get("mnemonic") === mnemonic;
          }),
          monitor.getByRole("button", { name: "Refresh from source", exact: true }).click(),
        ]);
        assert.ok(reply.ok(), "OFR " + mnemonic + " HTTP " + reply.status());
        const data = (await reply.json())[mnemonic].timeseries;
        assert.ok(data.aggregation.length > 1700);
        const withdrawn = new Set(data.disclosure_edits.map(([date]) => date));
        latest.set(id, data.aggregation.findLast(([date, amount]) => amount != null && !withdrawn.has(date)));
        await status.filter({ hasText: /new or revised observations[.]/ }).waitFor();
        await checkVisible(id, title);
        assert.match(await monitor.locator("#feed-description").innerText(),
          mnemonic.endsWith("-P") ? /one trading day later/ : /quarterly review/);
      }
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
      await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
      await context.setOffline(true);
      await page.reload();
      for (const [id, title] of [...feeds].reverse()) await checkVisible(id, title);
      await monitor.getByRole("heading", { name: firstTitle, exact: true }).scrollIntoViewIfNeeded();
      await mkdir("dist/browser-review", { recursive: true });
      await page.screenshot({ path: "dist/browser-review/ofr-repo-" + phone.split(" ")[0].toLowerCase() + ".png" });
      await monitor.locator("#feed-cutoff").fill("2023-03-17");
      await monitor.getByRole("button", { name: "View saved data", exact: true }).click();
      await monitor.getByText("No certified value is available by this cutoff.", { exact: true }).waitFor();
      assert.equal(await observations.count(), 0);
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
  });
}

test("Hugging Face catalogue and scoped assistant tools call the WebAssembly engine", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const calls = [];
    const folders = [];
    const cors = { "Access-Control-Allow-Origin": origin, "Access-Control-Allow-Headers": "authorization, content-type" };
    const response = (...tool_calls) => ({ choices: [{ message: { tool_calls } }] });
    const toolCall = (id, name, args) => ({ id, function: { name, arguments: JSON.stringify(args) } });
    const key = "fixture-key";
    await context.route("https://router.huggingface.co/v1/models", async (route) => {
      folders.push(route.request().headers());
      await route.fulfill({ headers: cors, json: { data: [
        { id: "fixture/available", providers: [{ provider: "test-provider", status: "live", supports_tools: true }] },
        { id: "fixture/no-tools", providers: [{ provider: "test-provider", status: "live", supports_tools: false }] },
      ] } });
    });
    await context.route("https://router.huggingface.co/v1/chat/completions", async (route) => {
      if (route.request().method() === "OPTIONS") {
        await route.fulfill({ status: 204, headers: { ...cors, "Access-Control-Allow-Methods": "POST, OPTIONS" } });
        return;
      }
      const body = route.request().postDataJSON();
      calls.push({ body, authorization: route.request().headers().authorization });
      let json;
      switch (calls.length) {
        case 1: json = response(
          toolCall("check-study", "run_march_2023_study", { funding_freeze: true }),
          toolCall("unapproved", "list_workspace_datasets", {}),
        ); break;
        case 3: json = response(toolCall("approved", "run_workspace_clearing", {
          dataset: "bis-march-2023", known_by: new Date().toISOString(),
        })); break;
        case 5: json = response(toolCall("attached", "run_attached_calculation", {})); break;
        default: json = { choices: [{ message: { content: "I ran the requested calculation." } }] };
      }
      await route.fulfill({ headers: cors, json });
    });
    const page = await context.newPage();
    await page.goto(url + "#connections");
    await page.locator("#assistant-provider").selectOption("hf");
    await page.getByLabel("API key or token").fill(key);
    await page.getByRole("button", { name: "List models" }).click();
    await page.getByText("1 model available.", { exact: false }).waitFor();
    assert.equal(folders.length, 1);
    assert.equal(folders[0].authorization, undefined);
    await page.getByLabel("Model name").fill("fixture/available");
    await page.locator("#assistant-route").selectOption("test-provider");
    await page.getByRole("button", { name: "Use the March 2023 comparison" }).click();
    await page.getByRole("button", { name: "Run task" }).click();
    await page.getByRole("heading", { name: "Assistant result" }).waitFor();
    assert.equal(calls.length, 2);
    assert.equal(calls[0].authorization, "Bearer " + key);
    assert.equal(calls[0].body.model, "fixture/available:test-provider");
    assert.ok(!calls[0].body.tools.some(({ function: tool }) => tool.name === "list_workspace_datasets"));
    const [study, refused] = calls[1].body.messages.filter((message) => message.role === "tool")
      .map((message) => JSON.parse(message.content));
    assert.equal(study.institutions_with_shortfall, 8);
    assert.equal(study.result_checksum, "97337a20f01d64509d87964e8c99375b6e113a0382eb3044fb579d5f6099ae0b");
    assert.match(refused.error, /outside the scope/);
    await importDataset(page);
    await page.getByRole("link", { name: "Connections" }).click();
    await page.getByLabel("Allow results from this workspace for this task").check();
    await page.getByLabel("Task", { exact: true }).fill("Calculate clearing with the dataset I just imported.");
    await page.getByRole("button", { name: "Run task" }).click();
    await page.getByText("run workspace clearing", { exact: true }).waitFor();
    assert.equal(calls.length, 4);
    assert.ok(calls[2].body.tools.some(({ function: tool }) => tool.name === "run_workspace_clearing"));
    assert.equal(await page.getByLabel("Allow results from this workspace for this task").isChecked(), false);
    const cleared = JSON.parse(calls[3].body.messages.find((message) => message.role === "tool").content);
    assert.equal(cleared.dataset, "bis-march-2023");
    assert.equal(cleared.unpaid, 0);
    await page.getByText("Attach calculation inputs", { exact: true }).click();
    await page.locator("#assistant-calculation-file").setInputFiles("fixtures/fire-sale/calibration.json");
    await page.getByLabel("Task", { exact: true }).fill("Fit the local sale history.");
    await page.getByRole("button", { name: "Run task" }).click();
    await page.getByText("run attached calculation", { exact: true }).waitFor();
    assert.equal(calls.length, 6);
    assert.ok(calls[4].body.tools.some(({ function: tool }) => tool.name === "run_attached_calculation"));
    assert.ok(!calls[4].body.tools.some(({ function: tool }) => tool.name === "list_workspace_datasets"));
    const attached = JSON.parse(calls[5].body.messages.find((message) => message.role === "tool").content);
    assert.equal(attached.later_events, 2);
    assert.equal(attached.verification.usable, true);
    assert.equal(attached.sales, undefined);
    assert.equal(attached.input, undefined);
  } finally {
    await browser.close();
  }
});

test("custom price history and original 6.2.4 files work through the browser controls", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ viewport: { width: 395, height: 855 } });
    await page.goto(url + "#scenarios");
    await page.locator("#method").selectOption("price_fit");
    await page.getByText("Edit inputs and calculation settings", { exact: true }).click();
    await page.getByRole("button", { name: "Load an editable template" }).click();
    await page.getByText("The editor is ready.", { exact: false }).waitFor();
    const caseFile = JSON.parse(await page.locator("#scenario-content").inputValue());
    caseFile.asset_id = "my-price-series";
    await page.locator("#scenario-content").fill(JSON.stringify(caseFile));
    await page.getByRole("button", { name: "Run scenario" }).click();
    await page.getByText("Calculation used your inputs.", { exact: true }).waitFor({ timeout: 15_000 });
    await page.getByText("On later sales", { exact: true }).waitFor();
    const [result] = await Promise.all([
      page.waitForEvent("download"),
      page.getByRole("button", { name: "Save result", exact: true }).click(),
    ]);
    assert.equal(JSON.parse(await readFile(await result.path(), "utf8")).input.asset_id, "my-price-series");
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);

    await page.getByRole("link", { name: "Workspaces", exact: true }).click();
    await page.locator("#archive-format").selectOption("original");
    const source = JSON.parse(await readFile("fixtures/legacy-snapshot/export.json", "utf8"));
    const data = (name, value) => ({ name, mimeType: "application/json", buffer: Buffer.from(JSON.stringify(value)) });
    await page.locator("#archive-manifest").setInputFiles(data("snapshot.json", source.snapshot));
    await page.locator("#archive-files").setInputFiles("fixtures/legacy-snapshot/panel.csv");
    await page.locator("#archive-mappings").setInputFiles(data("mappings.json", { [source.files[0].code]: source.files[0].csv.mapping }));
    await page.getByRole("button", { name: "Verify and import archive" }).click();
    await page.getByText("Archive verified and saved.", { exact: true }).waitFor();
    await page.locator("#archive-list summary").first().click();
    await page.getByRole("button", { name: "Inspect snapshot" }).click();
    await page.locator("#archive-list pre").filter({ hasText: '"available": true' }).waitFor();
  } finally {
    await browser.close();
  }
});

test("imports a chosen HTTPS source and shows the individual certified records", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block", viewport: { width: 1440, height: 1070 } });
    await context.route("https://data.example/finance/*", async (route) => {
      const filename = new URL(route.request().url()).pathname.split("/").at(-1);
      assert.ok(datasetFiles.some(([, expected]) => expected === filename));
      assert.equal(route.request().headers().authorization, undefined);
      await route.fulfill({ path: "examples/bis-march-2023/" + filename, headers: { "Access-Control-Allow-Origin": origin } });
    });
    const page = await context.newPage();
    await page.goto(url);
    await page.getByText("Import from a web source", { exact: true }).click();
    for (const [input, filename] of datasetFiles) {
      await page.locator("#" + input + "-url").fill("https://data.example/finance/" + filename);
    }
    await page.getByRole("button", { name: "Fetch and check files" }).click();
    await page.getByText(/Checked and saved 1 observation and 1 network version/).waitFor();
    await page.getByRole("button", { name: "Inspect data", exact: true }).click();
    await page.getByRole("heading", { name: "Available records" }).waitFor();
    await page.getByText("Observations and receipts", { exact: true }).click();
    const observed = page.getByRole("region", { name: "Source observations" });
    await observed.getByText("BIS · CBS.BANK_CLAIMS.SELECTED_10", { exact: true }).waitFor();
    assert.equal(await observed.getByText("Unknown", { exact: true }).count(), 1);
    await page.getByText("Payment network and receipts", { exact: true }).click();
    const claims = page.getByRole("region", { name: "Who owes whom (USD)" });
    assert.equal(await claims.locator("tbody tr").count(), 50);
    await page.getByRole("button", { name: "Next", exact: true }).click();
    assert.equal(await claims.locator("tbody tr").count(), 40);
    await page.getByText("Payment network and receipts", { exact: true }).click();
    await page.getByText("Observations and receipts", { exact: true }).click();
    await page.getByRole("button", { name: "Run clearing", exact: true }).click();
    await page.getByText("0 USD unpaid", { exact: true }).waitFor();
    await page.screenshot({ path: "dist/browser-review/workspace-desktop.png", fullPage: true });
  } finally {
    await browser.close();
  }
});

test("updates the offline app when requested and keeps workspace data", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage();
    await page.goto(url);
    await importDataset(page);
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    serviceWorkerRevision = true;
    await page.evaluate(async () => (await navigator.serviceWorker.ready).update().then(() => null));
    await page.getByText("An updated app is ready.", { exact: true }).waitFor();
    await Promise.all([
      page.waitForEvent("load"),
      page.getByRole("button", { name: "Reload to update" }).click(),
    ]);
    await page.getByRole("button", { name: "Run clearing", exact: true }).click();
    await page.getByText("0 USD unpaid", { exact: true }).waitFor();
    assert.equal(await page.getByRole("button", { name: "Reload to update" }).isVisible(), false);
  } finally {
    serviceWorkerRevision = false;
    await browser.close();
  }
});

test("the browser connects to modern and handshake-based MCP endpoints", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const modernCalls = [];
    const earlierCalls = [];
    const sample = " test Ω ";
    const base = "examples/bis-march-2023/";
    const [manifest_json, observations_csv, exposures_csv] = await Promise.all(datasetFiles.map(([, name]) => readFile(base + name, "utf8")));
    const beacon_dataset = { schema_version: 1, manifest_json, observations_csv, exposures_csv };
    await context.route("https://mcp.fixture.example/*", async (route) => {
      const request = route.request();
      const headers = request.headers();
      const cors = {
        "Access-Control-Allow-Origin": origin,
        "Access-Control-Allow-Methods": "POST, OPTIONS",
        "Access-Control-Allow-Headers": headers["access-control-request-headers"] ?? "authorization, content-type",
        "Access-Control-Expose-Headers": "Mcp-Session-Id",
      };
      if (request.method() === "OPTIONS") return route.fulfill({ status: 204, headers: cors });
      const body = request.postDataJSON();
      const envelope = (result) => ({ jsonrpc: "2.0", id: body.id, result });
      const inputSchema = { type: "object", properties: {
        series: { type: "string", "x-mcp-header": "Series" },
      }, required: ["series"] };
      assert.equal(headers.authorization, "Bearer fixture-mcp-token");
      assert.equal(headers.cookie, undefined);
      if (request.url().endsWith("/modern")) {
        modernCalls.push(body.method);
        assert.equal(headers["mcp-method"], body.method);
        assert.equal(headers["mcp-protocol-version"], "2026-07-28");
        assert.equal(body.params._meta["io.modelcontextprotocol/protocolVersion"], "2026-07-28");
        switch (body.method) {
          case "server/discover":
            return route.fulfill({ headers: cors, json: envelope({ serverInfo: { name: "Modern test server" }, capabilities: { tools: {} } }) });
          case "tools/list":
            return route.fulfill({ headers: cors, json: envelope({ tools: [{ name: "read_series", inputSchema }] }) });
          case "tools/call":
            assert.equal(headers["mcp-name"], "read_series");
            assert.equal(headers["mcp-param-series"], "=?base64?" + Buffer.from(sample).toString("base64") + "?=");
            assert.equal(body.params.arguments.series, sample);
            return route.fulfill({ headers: cors, contentType: "text/event-stream",
              body: 'data: {"jsonrpc":"2.0","method":"notifications/progress"}\n\n'
                + "data: " + JSON.stringify(envelope({ structuredContent: { points: 7, beacon_dataset } })) + "\n\n" });
        }
      } else {
        earlierCalls.push(body.method);
        switch (body.method) {
          case "server/discover":
            return route.fulfill({ status: 400, headers: cors, json: { jsonrpc: "2.0", id: body.id, error: { code: -32601, message: "Requires initialization" } } });
          case "initialize":
            return route.fulfill({ headers: { ...cors, "Mcp-Session-Id": "fixture-session" },
              json: envelope({ serverInfo: { name: "Earlier test server" }, protocolVersion: "2025-11-25", capabilities: { tools: {} } }) });
          case "notifications/initialized":
            assert.equal(headers["mcp-session-id"], "fixture-session");
            return route.fulfill({ status: 202, headers: cors });
          case "tools/list":
            assert.equal(headers["mcp-session-id"], "fixture-session");
            assert.equal(headers["mcp-protocol-version"], "2025-11-25");
            return route.fulfill({ headers: cors, json: envelope({ tools: [{ name: "read_series", inputSchema }] }) });
          case "tools/call":
            assert.equal(headers["mcp-session-id"], "fixture-session");
            assert.equal(headers["mcp-method"], undefined);
            assert.equal(body.params.arguments.series, sample);
            return route.fulfill({ headers: cors, json: envelope({ structuredContent: { points: 9 } }) });
        }
      }
      throw new Error("Unexpected test request " + body.method);
    });

    const page = await context.newPage();
    await page.goto(url + "#connections");
    for (const [era, count] of [["modern", 7], ["earlier", 9]]) {
      await page.getByLabel("MCP server address").fill("https://mcp.fixture.example/" + era);
      await page.getByLabel("Access token (if required)").fill("fixture-mcp-token");
      await page.getByRole("button", { name: "Connect and list tools" }).click();
      await page.getByText(era === "modern" ? /Modern test server · 1 tool/ : /Earlier test server · 1 tool/).waitFor();
      await page.getByLabel("Tool input (JSON)").fill(JSON.stringify({ series: sample }));
      await page.getByRole("button", { name: "Run selected tool" }).click();
      await page.locator("#mcp-output").filter({ hasText: '"points": ' + count }).waitFor();
      if (era === "modern") {
        await page.getByRole("button", { name: "Check and save dataset", exact: true }).click();
        await page.getByText(/Checked and saved 1 observation and 1 network version/).waitFor();
      }
      await page.getByRole("button", { name: "Disconnect", exact: true }).click();
      assert.equal(await page.getByLabel("Access token (if required)").inputValue(), "");
    }
    assert.deepEqual(modernCalls, ["server/discover", "tools/list", "tools/call"]);
    assert.deepEqual(earlierCalls, ["server/discover", "initialize", "notifications/initialized", "tools/list", "tools/call"]);
  } finally {
    await browser.close();
  }
});

test("Claude Messages can run a certified BEACON tool and receive its receipt", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const calls = [];
    await context.route("https://api.anthropic.com/v1/*", async (route) => {
      const request = route.request();
      const headers = request.headers();
      const cors = { "Access-Control-Allow-Origin": origin, "Access-Control-Allow-Methods": "GET, POST, OPTIONS",
        "Access-Control-Allow-Headers": headers["access-control-request-headers"] ?? "content-type" };
      if (request.method() === "OPTIONS") return route.fulfill({ status: 204, headers: cors });
      assert.equal(headers["x-api-key"], "fixture-claude-key");
      assert.equal(headers["anthropic-version"], "2023-06-01");
      assert.equal(headers["anthropic-dangerous-direct-browser-access"], "true");
      assert.equal(headers.authorization, undefined);
      if (request.url().endsWith("/models")) return route.fulfill({ headers: cors, json: { data: [{ id: "mock-claude" }] } });
      const body = request.postDataJSON();
      calls.push(body);
      if (calls.length === 1) return route.fulfill({ headers: cors, json: {
        content: [{ type: "tool_use", id: "tooluse-stress", name: "run_march_2023_study", input: { funding_freeze: true } }],
      } });
      return route.fulfill({ headers: cors, json: { content: [{ type: "text", text: "The certified tool found unpaid claims." }] } });
    });
    const page = await context.newPage();
    await page.goto(url + "#connections");
    await page.locator("#assistant-provider").selectOption("anthropic");
    await page.getByLabel("API key or token").fill("fixture-claude-key");
    await page.getByRole("button", { name: "List models", exact: true }).click();
    await page.getByText("1 model available.", { exact: false }).waitFor();
    await page.getByLabel("Model name").fill("mock-claude");
    await page.getByLabel("Task", { exact: true }).fill("Run the real banking study.");
    await page.getByRole("button", { name: "Run task" }).click();
    await page.getByText("The certified tool found unpaid claims.", { exact: true }).waitFor();
    assert.equal(calls.length, 2);
    assert.ok(calls[0].tools.find((tool) => tool.name === "run_march_2023_study")?.input_schema);
    const toolReply = calls[1].messages.at(-1).content[0];
    assert.equal(toolReply.tool_use_id, "tooluse-stress");
    assert.equal(JSON.parse(toolReply.content).institutions_with_shortfall, 8);
  } finally {
    await browser.close();
  }
});

test("the source catalogue opens a certified dataset and reloads saved HTTPS sources", { timeout: 60_000 }, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext({ serviceWorkers: "block" });
    const prefix = "https://my-data.fixture.example/";
    const publicFiles = "examples/bis-march-2023/";
    const custom = { ...JSON.parse(await readFile(publicFiles + "manifest.json", "utf8")),
      title: "Bank claims copy", dataset_id: "bank-claims-copy" };
    await context.route(prefix + "*", async (route) => {
      const filename = new URL(route.request().url()).pathname.slice(1);
      const headers = { "Access-Control-Allow-Origin": origin };
      if (filename === "manifest.json") await route.fulfill({ headers, json: custom });
      else await route.fulfill({ headers, path: publicFiles + filename });
    });
    const page = await context.newPage();
    await page.goto(url);
    await page.getByRole("link", { name: "Find a data source" }).click();
    await page.getByRole("heading", { name: "Data sources", exact: true }).waitFor();
    await page.getByLabel("Find a series").fill("sonia");
    await page.locator("#sources-official").getByRole("button", { name: "Open series", exact: true }).click();
    await page.getByRole("heading", { name: "UK overnight funding rate (SONIA)", exact: true }).waitFor();
    await page.getByRole("link", { name: "Data sources", exact: true }).click();
    await page.getByRole("button", { name: "Use BIS dataset" }).click();
    await page.getByText("The certified March 2023 BIS dataset is ready.", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Run clearing", exact: true }).click();
    await page.getByText("0 USD unpaid", { exact: true }).waitFor();
    await page.getByRole("link", { name: "Data sources", exact: true }).click();
    await page.getByLabel("Source name").fill("Own future revisions");
    for (const [input, file] of datasetFiles) await page.locator("#sources-" + input).fill(prefix + file);
    await page.getByRole("button", { name: "Save source", exact: true }).click();
    await page.getByText("Saved “Own future revisions” in this browser workspace.").waitFor();
    await page.reload();
    await page.locator("#sources-custom").getByRole("button", { name: "Fetch and check" }).click();
    await page.locator("#sources-custom-status").filter({ hasText: "Checked and saved 1 observation and 1 network version." }).waitFor();
    await page.getByRole("link", { name: "Import data", exact: true }).click();
    assert.equal(await page.locator("#dataset").inputValue(), "bank-claims-copy");
  } finally {
    await browser.close();
  }
});

test("BEA GDP revisions stay distinct on an iPhone and reopen offline", {
  timeout: 60_000, skip: !process.env.BEACON_TEST_BEA_XLSX,
}, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#sources");
    await page.getByRole("link", { name: "Open GDP release history" }).click();
    await page.getByRole("heading", { name: "US output and income", exact: true }).waitFor();
    const estimates = page.locator("#gdp-list");
    async function ask(cutoff, text) {
      await page.getByLabel("Quarter").fill("2024Q1");
      await page.getByLabel("Known by (UTC)").fill(cutoff);
      await page.getByRole("button", { name: "Show estimates" }).click();
      await page.locator("#gdp-summary").getByText("Known by " + cutoff, { exact: false }).waitFor();
      await estimates.getByText(text, { exact: true }).waitFor();
    }
    await page.getByRole("button", { name: "Refresh official history" }).click();
    await page.locator("#gdp-status").getByText(/estimates added to the workspace/).waitFor();
    await ask("2024-05-30T12:29:59Z", "Real GDP growth 1.6% annualized");
    assert.equal(await estimates.locator("li").count(), 1);
    await estimates.getByText("Release and receipt details").click();
    const original = await estimates.getByText(/^First seen in this workspace /).innerText();
    await ask("2024-05-30T12:30:00Z", "Real GDP growth 1.3% annualized");
    assert.equal(await estimates.locator("li").count(), 2);
    assert.ok(await estimates.getByText("Real GDI growth 1.5% annualized").isVisible());

    await page.getByLabel("Or choose a file").setInputFiles(process.env.BEACON_TEST_BEA_XLSX);
    await page.getByRole("button", { name: "Check and import" }).click();
    await page.getByText("Workbook checked. Every estimate was already saved.").waitFor();
    await ask("2024-05-30T12:29:59Z", "Real GDP growth 1.6% annualized");
    await estimates.getByText("Release and receipt details").click();
    assert.equal(await estimates.getByText(/^First seen in this workspace /).innerText(), original);
    const [csv] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Save CSV" }).click(),
    ]);
    assert.match(await readFile(await csv.path(), "utf8"), /2024Q1,2024-04-25,advance,28284\.5,,1\.6/);
    const [exported] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Save JSON" }).click(),
    ]);
    const view = JSON.parse(await readFile(await exported.path(), "utf8"));
    assert.equal(view.releases[0].release.real_gdp_growth_annualized_pct, 1.6);
    await page.getByLabel("Use this clock").selectOption("local");
    await page.getByRole("button", { name: "Show estimates" }).click();
    await page.getByText("No estimates were available for that selection.").waitFor();

    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await ask("2024-05-30T12:30:00Z", "Real GDP growth 1.3% annualized");
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    await mkdir("dist/browser-review", { recursive: true });
    await page.screenshot({ path: "dist/browser-review/bea-iphone.png", fullPage: true });

    await page.getByRole("link", { name: "Workspaces", exact: true }).click();
    const [backup] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Save workspace backup" }).click(),
    ]);
    const envelope = JSON.parse(await readFile(await backup.path(), "utf8"));
    assert.ok(envelope.state.bea.releases.length >= 1079);
    assert.match(envelope.state.bea.content_sha256, /^[a-f0-9]{64}$/);
    await page.getByLabel("Backup file").setInputFiles(await backup.path());
    await page.getByRole("button", { name: "Verify and open as a new workspace" }).click();
    await page.getByText("Backup verified and opened as a separate workspace.").waitFor();
    await page.goto(url + "#gdp-history");
    await ask("2024-05-30T12:29:59Z", "Real GDP growth 1.6% annualized");
    assert.equal(await estimates.locator("li").count(), 1);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

test("the EBA source opens a portfolio calculation and exports and replays on a phone", { timeout: 65_000 }, async () => {
  await mkdir("dist/browser-review", { recursive: true });
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    await context.addInitScript(() => {
      window.testScenarioTools = {};
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => { window.testScenarioTools[tool.name] = tool; } },
      });
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#sources");
    await page.getByRole("button", { name: "Open portfolio analysis" }).click();
    assert.equal(await page.locator("#method").inputValue(), "portfolio_overlap");
    await page.getByRole("button", { name: "Run scenario" }).click();
    await page.getByText(/25% cutoff/).waitFor({ timeout: 18_000 });
    await page.getByText(/7 missing positions/).waitFor();
    await page.getByText("Compare institutions", { exact: true }).click();
    await page.getByText("Highest similarity scores", { exact: true }).waitFor();
    assert.equal(await page.locator(".portfolio-table").evaluateAll((tables) =>
      tables.length === 2 && tables.every((table) => table.scrollWidth <= table.clientWidth)), true);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await page.screenshot({ path: "dist/browser-review/portfolio-iphone.png", fullPage: true });

    await page.getByLabel("Minimum share (%)").fill("100");
    await page.getByRole("button", { name: "Recalculate holders" }).click();
    await page.getByText(/0 institutions hold.*100% cutoff/).waitFor();
    const readDownload = async (label) => {
      const [saved] = await Promise.all([
        page.waitForEvent("download"), page.getByRole("button", { name: label, exact: true }).click(),
      ]);
      return readFile(await saved.path(), "utf8");
    };
    assert.match(await readDownload("Save pairs CSV"), /signed_cosine/);
    const exported = await readDownload("Save result");
    assert.equal(JSON.parse(exported).unwind.minimum_share, 1);
    const prepared = JSON.parse(await readDownload("Save inputs"));
    assert.equal(prepared.schema_version, 1);
    assert.equal(prepared.method, "portfolio_overlap");
    assert.deepEqual(prepared.input, JSON.parse(exported).case);
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    const verified = await page.evaluate(async (report_json) => {
      const reply = await window.testScenarioTools.beacon_verify_scenario.execute({ method: "portfolio_overlap", report_json });
      return JSON.parse(reply.content[0].text);
    }, exported);
    assert.equal(verified.replayed, true);
    assert.equal(verified.input_checksum, JSON.parse(exported).input_sha256);
    assert.equal(verified.focus.minimum_share, 1);
    assert.match(verified.report_sha256, /^[0-9a-f]{64}$/);

    const chooser = page.getByRole("combobox", { name: "Method", exact: true });
    await chooser.selectOption("priority");
    await page.getByText("Open saved inputs", { exact: true }).click();
    await page.getByLabel("Saved scenario inputs (JSON)").setInputFiles({
      name: "inputs.json", mimeType: "application/json", buffer: Buffer.from(JSON.stringify(prepared)),
    });
    await page.getByRole("button", { name: "Run saved inputs", exact: true }).click();
    await page.getByText("Saved scenario inputs recalculated.", { exact: true }).waitFor();
    assert.equal(await chooser.inputValue(), "portfolio_overlap");
    assert.deepEqual(JSON.parse(await readDownload("Save result")), JSON.parse(exported));

    await page.getByRole("button", { name: "Queue saved inputs", exact: true }).click();
    await page.getByRole("heading", { name: "Saved jobs", exact: true }).waitFor();
    const jobs = page.locator("#queue-list");
    const first = jobs.locator("article").filter({ hasText: "Job 1 · Portfolio overlap" });
    await first.getByRole("button", { name: "Cancel job" }).click();
    await first.getByText(/Canceled.*saved scenario inputs/).waitFor();
    await first.getByRole("button", { name: "Retry job" }).click();
    const retry = jobs.locator("article").filter({ hasText: "Job 2 · Portfolio overlap" });
    await retry.getByText(/Queued.*saved scenario inputs/).waitFor();
    await page.reload();
    await retry.getByText(/Queued.*saved scenario inputs/).waitFor();
    await page.getByRole("button", { name: "Process queued jobs" }).click();
    await retry.getByRole("button", { name: "View result" }).click();
    await page.getByText(/0 institutions hold.*100% cutoff/).waitFor();
    assert.deepEqual(JSON.parse(await readDownload("Save result")), JSON.parse(exported));

    await page.getByRole("link", { name: "Workspaces", exact: true }).click();
    await page.locator("#replay-method").selectOption("portfolio_overlap");
    await page.locator("#replay-file").setInputFiles({ name: "portfolio.json", mimeType: "application/json", buffer: Buffer.from(exported) });
    await page.getByRole("button", { name: "Verify and replay" }).click();
    await page.getByText("Verified. The calculation reproduced the saved result.", { exact: true }).waitFor();
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

test("UK funding opens from Data sources and fits again offline on a phone", { timeout: 65_000 }, async () => {
  await mkdir("dist/browser-review", { recursive: true });
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#sources");
    await page.waitForFunction(() => navigator.serviceWorker?.controller);
    await page.getByRole("button", { name: "Open UK funding" }).click();
    assert.ok(await page.getByRole("checkbox", { name: "United Kingdom" }).isChecked());
    assert.equal(await page.getByRole("checkbox", { name: "United States" }).isChecked(), false);
    await page.locator("#liquidity-through").fill("2026-10-31");
    await page.getByRole("button", { name: "Train liquidity models" }).click();
    await page.getByText("Funding stress map is ready. Saved in this browser workspace.").waitFor({ timeout: 20_000 });
    await page.locator("#liquidity-view").selectOption("isolation");
    await page.locator("#liquidity-day").fill("2022-09-28");
    const card = page.locator(".liquidity-market").filter({ has: page.getByRole("heading", { name: "United Kingdom", exact: true }) });
    await card.getByText("Signals behind this score").click();
    await card.getByText("Overnight borrowing premium (SONIA minus Bank Rate)", { exact: true }).waitFor();
    assert.equal(await card.locator('[aria-label="Score changes by funding signal"] dd').count(), 5);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    await page.screenshot({ path: "dist/browser-review/sterling-iphone.png", fullPage: true });

    await context.setOffline(true);
    await page.reload();
    await page.getByRole("heading", { name: "Funding stress map", exact: true }).waitFor();
    await page.locator("#liquidity-through").fill("2022-12-31");
    await page.getByRole("button", { name: "Train liquidity models" }).click();
    await page.getByText("Funding stress map is ready. Saved in this browser workspace.").waitFor({ timeout: 15_000 });
    const [exported] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Export result", exact: true }).click(),
    ]);
    const result = JSON.parse(await readFile(await exported.path(), "utf8"));
    assert.deepEqual(result.input.selection.markets, ["united_kingdom"]);
    assert.equal(result.input.selection.through, "2022-12-31");
    assert.equal(result.markets[0].features.length, 5);
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

async function checkOutlookOnPhone(phone, engine) {
  const browser = await engine.launch();
  try {
    const context = await browser.newContext(devices[phone]);
    await context.addInitScript(() => {
      window.outlookTools = {};
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => { window.outlookTools[tool.name] = tool; } },
      });
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#sources");
    await page.getByRole("link", { name: "Open forecast study" }).click();
    await page.getByRole("heading", { name: "Forecast study", exact: true }).waitFor();
    for (const id of ["production", "housing", "payrolls"]) {
      await page.locator("#outlook-" + id).setInputFiles(resolve(process.env.BEACON_OUTLOOK_BOOKS, id + ".xlsx"));
    }
    await page.getByRole("button", { name: "Run forecast study" }).click();
    await page.getByText("Forecast study is ready.", { exact: true }).waitFor({ timeout: 22_000 });
    await page.locator("#outlook-selection").selectOption({ label: "Payroll employment · 3 months" });
    await page.getByText(/50 of 81 later values fell inside its forecast range/).waitFor();
    await page.getByText("Inspect a forecast month", { exact: true }).click();
    await page.getByText(/Most recent training outcome available by/).waitFor();
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth), true);
    if (phone === "iPhone 15") {
      await mkdir("dist/browser-review", { recursive: true });
      await page.screenshot({ path: "dist/browser-review/forecast-iphone.png", fullPage: true });
    }

    const [file] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Save report JSON" }).click(),
    ]);
    const buffer = await readFile(await file.path());
    const report = JSON.parse(buffer);
    assert.equal(report.sections.length, 6);
    assert.ok(report.sections.every((section) => !section.retrospective_pass));
    const summary = await page.evaluate(async (input_json) => {
      const reply = await window.outlookTools.beacon_fit_forecast_study.execute({ input_json });
      return JSON.parse(reply.content[0].text);
    }, JSON.stringify(report.input));
    assert.equal(summary.input_sha256, report.input_sha256);
    assert.equal(summary.checks[5].metrics[4].covered, 50);

    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await page.getByText("Open a saved study", { exact: true }).click();
    await page.locator("#outlook-file").setInputFiles({ name: "study.json", mimeType: "application/json", buffer });
    await page.getByRole("button", { name: "Verify and replay study" }).click();
    await page.getByText("The forecast study reproduced exactly.", { exact: true }).waitFor();
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
}

for (const [phone, engine] of [["iPhone 15", webkit], ["Pixel 7", chromium]]) {
  test(phone + " opens the actual forecast workbooks and replays the study offline", {
    timeout: 75_000, skip: !process.env.BEACON_OUTLOOK_BOOKS,
  }, () => checkOutlookOnPhone(phone, engine));
}

async function exportSourceView(page) {
  const [file] = await Promise.all([
    page.waitForEvent("download"), page.getByRole("button", { name: "Save JSON", exact: true }).click(),
  ]);
  return JSON.parse(await readFile(await file.path(), "utf8"));
}

test("a custom CSV feed on Android preserves revisions, refuses drift and keeps keys out of the workspace", {
  timeout: 65_000,
}, async () => {
  const browser = await chromium.launch();
  try {
    const context = await browser.newContext(devices["Pixel 7"]);
    await context.addInitScript(() => {
      window.testSourceTools = {};
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => { window.testSourceTools[tool.name] = tool; } },
      });
    });
    const endpoint = "https://data.example.org/monthly.csv";
    const base = "date,rate,unit\n2024-01-31,5.411,percent\n2024-03-31,,percent\n";
    let response = base;
    const requests = [];
    await context.route(endpoint, async (route) => {
      const cors = {
        "Access-Control-Allow-Origin": origin, "Access-Control-Allow-Methods": "GET, OPTIONS",
        "Access-Control-Allow-Headers": "X-API-Key", "Content-Type": "text/csv",
      };
      if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers: cors });
      requests.push(route.request().headers()["x-api-key"]);
      await route.fulfill({ headers: cors, body: response });
    });
    const page = await context.newPage();
    await page.goto(url + "#sources");
    await page.getByRole("link", { name: "Connect a CSV or JSON feed" }).click();
    await page.getByRole("button", { name: "Set up a different source" }).click();
    for (const [field, contents] of [
      ["title", "My monthly rate"], ["endpoint", endpoint], ["id", "my-monthly-rate"],
      ["provider", "Review-Provider"], ["series_key", "Review/Monthly/Rate"], ["value_field", "rate"],
    ]) {
      await page.locator("#owned-" + field).fill(contents);
    }
    await page.getByLabel("Format", { exact: true }).selectOption("csv");
    await page.getByText("Verify the provider's unit field (optional)", { exact: true }).click();
    await page.getByLabel("Unit field", { exact: true }).fill("unit");
    await page.getByLabel("Expected unit", { exact: true }).fill("percent");
    await page.getByText("Access key for the next request (optional)", { exact: true }).click();
    await page.getByLabel("Key type").selectOption("api-key");
    await page.getByLabel("Access key", { exact: true }).fill("review-only-key");
    await page.getByRole("button", { name: "Preview source", exact: true }).click();
    await page.getByText(/2 of 2 rows selected · 1 blank value/).waitFor();
    await page.getByText("1 unreported periods inside the date range", { exact: true }).waitFor();
    assert.deepEqual(requests, ["review-only-key"]);
    assert.equal(await page.getByLabel("Access key", { exact: true }).inputValue(), "");
    assert.equal(await page.locator("#owned-saved").isVisible(), false);
    await page.getByRole("button", { name: "Save this source and data" }).click();
    await page.getByText("2 saved dates · 1 blank values").waitFor();
    const initial = await exportSourceView(page);
    const previewReceipt = await page.evaluate(async ([settings_json, response]) => {
      const { content } = await window.testSourceTools.beacon_preview_source.execute({ settings_json, response });
      return JSON.parse(content[0].text);
    }, [JSON.stringify(initial.source), base]);
    assert.equal(previewReceipt.response_sha256, initial.observations[0].response_sha256);

    response = base.replace("2024-03-31,,", "2024-03-31,5.379,");
    await page.getByRole("button", { name: "Refresh saved source" }).click();
    await page.getByText("2 saved dates · 0 blank values").waitFor();
    const revised = await exportSourceView(page);
    assert.equal(revised.observations[1].observation.revision, 2);
    assert.equal(revised.observations[0].first_seen_at, initial.observations[0].first_seen_at);
    response = response.replace("5.379,percent", "5.379,bp");
    await page.getByRole("button", { name: "Refresh saved source" }).click();
    await page.getByText("Row 2 uses an unexpected unit.").waitFor();
    assert.deepEqual((await exportSourceView(page)).observations, revised.observations);
    assert.deepEqual(requests, ["review-only-key", undefined, undefined]);

    await page.getByRole("link", { name: "Workspaces", exact: true }).click();
    const [file] = await Promise.all([page.waitForEvent("download"), page.locator("#backup").click()]);
    const saved = await readFile(await file.path());
    assert.ok(!saved.toString().includes("review-only-key"));
    assert.equal(JSON.parse(saved).state.custom_sources[0].records.length, 3);
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await page.locator("#restore-file").setInputFiles({ name: "saved.beacon-backup", mimeType: "application/json", buffer: saved });
    await page.locator("#restore-form button").click();
    await page.getByText("Backup verified and opened as a separate workspace.").waitFor();
    await page.goto(url + "#custom-sources");
    await page.getByRole("heading", { name: "My monthly rate", exact: true }).waitFor();
    await page.locator("#custom-sources").getByLabel("Known by (UTC)", { exact: true }).fill(initial.cutoff);
    await page.getByRole("button", { name: "View saved source" }).click();
    await page.getByText("2 saved dates · 1 blank values").waitFor();
    const reopened = await exportSourceView(page);
    assert.equal(reopened.input_digest, initial.input_digest);
    assert.deepEqual(reopened.observations, initial.observations);
  } finally {
    await browser.close();
  }
});

test("iPhone checks the live Treasury Bills feed, saves the preview and reopens the same data offline", {
  timeout: 65_000, skip: process.env.REVIEW_CUSTOM_SOURCES !== "true",
}, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#custom-sources");
    await page.getByRole("button", { name: "Use Treasury Bills settings" }).click();
    await page.getByLabel("HTTPS data address").waitFor();
    const endpoint = await page.getByLabel("HTTPS data address").inputValue();
    const original = await fetch(endpoint, { signal: AbortSignal.timeout(12_000) });
    assert.ok(original.ok);
    const provider = await original.json();
    assert.equal(provider.meta["total-pages"], 1);
    await page.getByRole("button", { name: "Preview source", exact: true }).click();
    await page.getByText(new RegExp(provider.data.length + " of " + provider.data.length + " rows selected · 0 blank")).waitFor();
    assert.equal(await page.locator("#owned-saved").isVisible(), false);
    await page.getByRole("button", { name: "Save this source and data" }).click();
    await page.getByText(provider.data.length + " saved dates · 0 blank values").waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    const first = await exportSourceView(page);
    assert.deepEqual(first.observations.map(({ observation: row }) => [row.period, row.value]),
      provider.data.map((row) => [row.record_date, Number(row.avg_interest_rate_amt)]));
    assert.ok(first.observations.every(({ observation: row }) => row.unit === "percent" && row.published_at === null));
    await page.getByRole("button", { name: "Refresh saved source" }).click();
    await page.getByText("0 new or revised observations saved.", { exact: true }).waitFor();
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await page.getByText(provider.data.length + " saved dates · 0 blank values").waitFor();
    const reopened = await exportSourceView(page);
    assert.deepEqual(reopened.observations, first.observations);
    assert.equal(reopened.unreported_periods, 0);
    assert.deepEqual(errors, []);
    await mkdir("dist/browser-review", { recursive: true });
    await page.screenshot({ path: "dist/browser-review/custom-source-iphone.png", fullPage: true });
  } finally {
    await browser.close();
  }
});

test("the monthly workbench fits the public archives on iPhone and replays offline", {
  timeout: 75_000, skip: !process.env.BEACON_OUTLOOK_BOOKS,
}, async () => {
  const browser = await webkit.launch();
  try {
    const context = await browser.newContext(devices["iPhone 15"]);
    await context.addInitScript(() => {
      window.monthlyTools = {};
      Object.defineProperty(document, "modelContext", {
        value: { registerTool: async (tool) => { window.monthlyTools[tool.name] = tool; } },
      });
    });
    const page = await context.newPage();
    const errors = [];
    page.on("pageerror", (error) => errors.push(error.message));
    await page.goto(url + "#forecast");
    await page.getByRole("link", { name: "Monthly forecast workbench" }).click();
    for (const id of ["production", "housing", "payrolls"]) {
      await page.locator("#monthly-" + id).setInputFiles(resolve(process.env.BEACON_OUTLOOK_BOOKS, id + ".xlsx"));
    }
    await page.getByRole("button", { name: "Fit the public study", exact: true }).click();
    await page.getByText(/57 of 82 observations fell in the forecast range/).waitFor({ timeout: 25_000 });
    await page.getByText("Below the preset standard for this historical comparison.", { exact: true }).waitFor();
    await page.getByText("Inspect an evaluation month", { exact: true }).click();
    await page.getByLabel("Evaluation month", { exact: true }).selectOption({ label: "2020-04" });
    await page.getByText("Observed -14.531 · Boosted trees 0.077", { exact: true }).waitFor();
    assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
    for (const name of ["Results on the same later months", "Signals used by the trees"]) {
      const width = await page.getByRole("region", { name, exact: true }).evaluate((region) => {
        const range = document.createRange();
        const numericCells = [...region.querySelectorAll("tbody td:not(:first-child), th:last-child")];
        return {
          fits: region.scrollWidth <= region.clientWidth + 1,
          wrapped: numericCells.filter((cell) => {
            range.selectNodeContents(cell);
            return range.getClientRects().length > 1;
          }).map((cell) => cell.textContent),
        };
      });
      assert.deepEqual(width, { fits: true, wrapped: [] }, name);
    }
    await mkdir("dist/browser-review", { recursive: true });
    await page.screenshot({ path: "dist/browser-review/monthly-forecast-iphone.png", fullPage: true });
    const [file] = await Promise.all([
      page.waitForEvent("download"), page.getByRole("button", { name: "Save result JSON", exact: true }).click(),
    ]);
    const buffer = await readFile(await file.path());
    const report = JSON.parse(buffer);
    const summary = await page.evaluate(async (input_json) => {
      const reply = await window.monthlyTools.beacon_fit_monthly_forecast.execute({ input_json });
      return JSON.parse(reply.content[0].text);
    }, JSON.stringify(report.input));
    assert.equal(summary.input_sha256, report.input_sha256);
    assert.deepEqual(summary.metrics, report.metrics);
    assert.equal(summary.retrospective_pass, false);
    await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
    await context.setOffline(true);
    await page.reload();
    await page.getByText("Open a saved result", { exact: true }).click();
    await page.locator("#monthly-report").setInputFiles({ name: "monthly.json", mimeType: "application/json", buffer });
    await page.getByRole("button", { name: "Verify and replay the result" }).click();
    await page.getByText("The monthly forecast reproduced exactly.", { exact: true }).waitFor({ timeout: 25_000 });
    assert.deepEqual(errors, []);
  } finally {
    await browser.close();
  }
});

for (const [screen, engine, device] of [
  ["desktop", chromium, { viewport: { width: 1280, height: 920 } }],
  ["iphone", webkit, devices["iPhone 15"]],
  ["android", chromium, devices["Pixel 7"]],
]) {
  test("the FDIC archive collects both live sources and reopens offline on " + screen, {
    timeout: 95_000, skip: process.env.REVIEW_FDIC_FAILURES !== "true",
  }, async () => {
    const browser = await engine.launch();
    try {
      const context = await browser.newContext(device);
      const page = await context.newPage();
      const errors = [];
      page.on("pageerror", (error) => errors.push(error.message));
      await page.goto(url + "#sources");
      await page.getByRole("link", { name: "Open U.S. bank failures", exact: true }).click();
      await page.getByRole("heading", { name: "U.S. bank failures", exact: true }).waitFor();
      assert.equal(await page.title(), "BEACON Rust");
      await page.getByRole("button", { name: "Refresh FDIC records", exact: true }).click();
      await page.getByText("Saved a checked FDIC edition.", { exact: true }).waitFor({ timeout: 30_000 });
      const summary = await page.locator("#bank-failures-summary").textContent();
      assert.match(summary, /^[3-9]\d{3} verified closure records/);
      await page.getByLabel("Closing year", { exact: true }).selectOption("2023");
      await page.locator("#bank-failures-map [data-state='CA']").click();
      const svb = page.getByText("2023-03-10 · Silicon Valley Bank", { exact: true });
      await svb.click();
      await page.getByText("Last reported assets · USD 209.03 billion", { exact: true }).waitFor();
      assert.ok(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth + 1));
      await mkdir("dist/browser-review", { recursive: true });
      await page.screenshot({ path: "dist/browser-review/fdic-failures-" + screen + ".png", fullPage: true });
      if (screen === "desktop") {
        const [file] = await Promise.all([
          page.waitForEvent("download"),
          page.getByRole("button", { name: "Save CSV", exact: true }).click(),
        ]);
        assert.match(await readFile(await file.path(), "utf8"), /2023-03-10,Silicon Valley Bank,Santa Clara,CA,24735,10539/);
      }
      await page.waitForFunction(() => Boolean(navigator.serviceWorker.controller));
      await context.setOffline(true);
      await page.reload();
      await page.getByText(summary, { exact: true }).waitFor();
      await page.locator("#bank-failures-query").getByLabel("Known by (UTC)", { exact: true }).fill("2000-10-01");
      await page.getByRole("button", { name: "Open saved edition", exact: true }).click();
      await page.getByText("This workspace had no FDIC edition by that cutoff.", { exact: true }).waitFor();
      assert.deepEqual(errors, []);
    } finally {
      await browser.close();
    }
  });
}

test("the monthly workbench on Android selects saved feeds and reports the missing vintage history", {
  timeout: 55_000,
}, async () => {
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage(devices["Pixel 7"]);
    await page.goto(url);
    await page.evaluate(async () => {
      const { connectEngine } = await import("./client.js");
      const { updateWorkspace } = await import("./workspace.js");
      const { run } = connectEngine();
      const template = await run({ action: "custom_source_defaults", treasury: true });
      const date = new Date().toISOString();
      const histories = [];
      for (const [id, type, rate] of [["sample-bills", "Treasury Bills", "5.411"], ["sample-notes", "Treasury Notes", "2.880"]]) {
        const source = {
          ...template, id, title: type, series_key: "QA/" + id,
          select: { field: "security_desc", value: type },
        };
        const payload = new TextEncoder().encode(JSON.stringify({ data: [{
          record_date: "2024-01-31", security_desc: type, avg_interest_rate_amt: rate,
        }] }));
        const next = await run({ action: "check_custom_source", payload,
          options: { source, started_at: date, received_at: date, save: true } });
        histories.push(next.history);
      }
      await updateWorkspace("default", (state) => { state.custom_sources = histories; });
    });
    await page.goto(url + "#monthly-forecast");
    await page.getByText("Fit from saved sources", { exact: true }).click();
    await page.getByLabel("Target", { exact: true }).selectOption("sample-bills");
    await page.getByRole("checkbox", { name: "Treasury Notes", exact: true }).check();
    await page.getByRole("button", { name: "Check and fit saved sources", exact: true }).click();
    await page.getByText("0 evaluation months · 0 range setting months · 148 excluded", { exact: true }).waitFor();
    await page.getByText("The selected history did not supply 24 range setting months and 48 evaluation months with enough earlier examples.").waitFor();
    assert.equal(await page.getByRole("table", { name: "Results on the same later months" }).count(), 0);
  } finally {
    await browser.close();
  }
});

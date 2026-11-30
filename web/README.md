# BEACON Rust in a browser

The browser preview is maintained on `codex/browser-wasm`. GitHub Actions builds the app for GitHub Pages, runs the shared Rust tests, and checks the browser workflow at the same path used by Pages. The first visit downloads the app. Once Workspaces shows that the browser has saved it, reload and use it offline.

The study, import and vintage checks, clearing, scenarios, model fits, and backup checks use `beacon-core`. A browser worker keeps calculations away from the page controls. The page loads its own files and makes no provider requests. Data selected for import stays on the device in browser storage (IndexedDB). The offline app cache contains only the published application files. A portable backup lets you move data to the Mac app and keep it if you clear site data.

## Browser parity review

| Capability | Browser preview | Evidence needed for parity |
| --- | --- | --- |
| March 2023 study, CSV import, receipt cutoffs, clearing and replay | Shared Rust calculations with browser file selection, JSON and CSV downloads. | Check exact input and result digests across browser and Mac, including later revisions and imported workspaces. |
| Priority, forced sales, funding, regulatory ratios, estimated links, and price fitting | Same numerical routines and replay checks, with sample controls and optional JSON input and saved price fit. | Compare each result across platforms and add the full native result views and option controls. |
| Workspace backup | Verify and open portable archives in a separate browser workspace. Save an archive from the browser. | Exercise native-to-browser and browser-to-native transfer, larger workspaces and failure recovery. |
| Official refresh, news, and alerts | Seven official series can refresh directly. Monitoring has a cutoff, scheduled refresh while the page is active, persistent threshold alerts and portable backups. | Add an approved route for the other providers and official news. Check mobile refresh and recovery under provider failure and browser suspension. |
| Reports, maps, legacy import and saved jobs | Clearing exports use the Mac PDF and spreadsheet templates plus JSON and CSV. Workspaces open portable 6.2.4 exports. Jobs keep the original inputs, can be canceled or retried and replay saved results. | Add maps and preparation from unconverted legacy files. Verify transfers and interrupted job recovery in actual mobile browsers. |
| Inference, Hugging Face and local assistants | Compatible browsers can offer the public study and model cards to an assistant through WebMCP. | Verify user-selected inference and Hugging Face on browser-safe routes. Local signed-in clients need a user-authorized connection to the native tools. A public page cannot start a desktop CLI or read macOS Keychain. |

Unkernel demonstrates a browser worker with a separate storage interface. BEACON follows that separation and compiles its own Rust engine directly to WebAssembly. It uses the browser’s own storage and keeps payment calculations runnable without a network relay. [Unkernel worker design](https://github.com/pithings/unkernel/blob/3ef745b6d1bbe3c0af1f96cb0ed5591bf7ea2d56/README.md) · [Web Worker reference](https://developer.mozilla.org/en-US/docs/Web/API/Web_Workers_API/Using_web_workers) · [Native messaging](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging)

The worker interface accepts named operations with JSON inputs and produces a result or validation error. For a new operation, use the existing Rust routine and add the same success, error, and replay examples to the desktop and browser checks before claiming parity. GitHub Pages hosts only the application files.

WebMCP is an experimental browser interface. When available, the registered tools can run the same public study shown on screen or read published model cards. The public tools carry no workspace or credential access. Hosted tests check registration and execution using a compatible test interface. [Chrome's WebMCP guide](https://developer.chrome.com/docs/ai/webmcp)

## Screen review

The desktop review checked the compact navigation, paper and ink colors, the two payment totals, the source panel and the results table. The browser uses the existing BEACON logo, real calculated rows and export buttons. On a narrow screen the navigation moves above the workspace, the source panel follows the result, and the amounts share a unit caption to keep all payment columns visible. Hosted checks capture both sizes after both cases run.

The mobile checks use WebKit with the iPhone 15 profile and Chromium with the Pixel 7 profile. Each imports CSVs, runs clearing, and reopens the saved dataset offline. These checks use test browsers on hosted runners. Actual iOS and Android hardware remain separate checks.

## Provider access check

On 30 November 2026, bounded requests from the Pages origin returned browser access headers for the ECB short-term rate, BIS credit ratio and New York Fed SOFR. The Bank of England Bank Rate CSV and Federal Reserve Board press feed returned successfully without an access header. The Bureau of Labor Statistics returned HTTP 405 to the browser permission check for a JSON request. These observations cover the named responses. The next monitoring review should check each series in a browser before enabling it and preserve a connection through the approved native tool for blocked routes. [ECB series](https://data.ecb.europa.eu/data/datasets/EST/EST.B.EU000A2X2A25.WT) · [BIS API](https://stats.bis.org/api-doc/v2/) · [New York Fed API](https://markets.newyorkfed.org/static/docs/markets-api.html) · [BLS API](https://www.bls.gov/developers/api_signature.htm)

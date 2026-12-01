# Model tools and assistant connections

Open **Models** to see what you can fit locally and read the cards for the original forecast models. Each card gives its job, training inputs, evaluation, limits, version and hardware use. The price-impact card opens the trainer or checks an exported fit and shows its own data and scores. [Model-card guidance](https://huggingface.co/docs/hub/en/model-cards) · [Apple Silicon compute review](reviews/apple-silicon-compute.md)

## Fit how sales change prices

Open **Scenarios**, choose **Fit price impact**, and select **Fit the sample prices**. The result shows how much the model expects the price to fall for each unit sold. It also shows the average price error on later sales for three methods. Export the fit as JSON. To use it, choose **Forced sales (fire sales)**, select **Run with saved price fit**, and open the scenario and fit files.

For your own data, start with the [sale history format](../fixtures/fire-sale/calibration.json). Record the sale time, the time its details became known, the number of units sold, the observed price and a reference price that accounts for market movements outside the sale. Give the reference source and choose the fit and check dates before fitting. Earlier records received after the fitting date stay out of the fit. The later check uses records known by its own cutoff. The report includes all observations and settings required for replay.

The fit limits the effect of unusually large errors (Huber loss) and compares it with ordinary least squares and assuming sales have no effect. It fits the same linear relationship used by the forced-sale model. Applying a fit requires the same asset, currency and data kind as the scenario. The later check must keep prices positive and perform at least as well as assuming no impact. Expand **Training and verification details** for training error, counts of invalid prices, exact cutoffs, excluded receipts, the method and input checksum. The result preserves the exact fit used in the scenario file. [Contagion Accounting](https://www.bis.org/publ/work908.htm) · [Training and backtest review](reviews/training-and-connectivity.md)

```sh
beacon scenario fit-price-impact > price-fit.json
beacon scenario replay-price-fit price-fit.json
beacon scenario fire-sale --price-fit price-fit.json > scenario-result.json
beacon scenario replay-fire-sale scenario-result.json
```

## Compare portfolio holdings

Use **Scenarios → Portfolio overlap** to compare positions published by the European Banking Authority or import your own portfolio file. Change the position group and minimum share to see who meets the rule. Save a full JSON report or the pair comparisons as CSV. The signed-in assistant's `run_portfolio_overlap` tool accepts a position group and minimum percent. Choose a local file in **Connections** or pass `--portfolio-file` and ask the assistant to use the selected file. In the browser, choose portfolio overlap when attaching calculation inputs. [Study and file format notes](../examples/eba-june-2025/)

## Run and verify scenarios with an assistant

`run_scenario` on Mac and `beacon_calculate_scenario` in the browser use the same calculations. Choose payment priority, forced sales, funding feedback, balance-sheet stress, estimated exposures, price impact, or portfolio overlap. Each tool returns a summary with the input checksum and a checksum of the complete calculation report. Balance-sheet results include the rule edition and count unavailable ratios. Estimated exposures carry their data origin.

Choose **Save inputs** after a calculation. On Mac, **Scenarios → Open saved inputs** reruns those settings. To use the case with a Mac assistant, select it under **Connections → Choose files for calculations → Choose scenario case** and ask the assistant to run it. The command-line tool can run the same file directly or make it available to Codex, Claude Code, Antigravity CLI or OpenCode.

```sh
beacon scenario run-case beacon-scenario-inputs.json > result.json
beacon mcp --scenario-case beacon-scenario-inputs.json
```

Call `run_scenario` with `{"use_selected_case":true}` to use the selected file, or supply a `method` and inline `input_json` and optional settings in a tool call. Case files carry `schema_version` set to `1`, the `method`, the `input`, and optional `settings` and `saved_fit` objects. The selected file stays local. The assistant receives the calculation summary. [Tool discovery and call format](https://modelcontextprotocol.io/specification/2026-07-28/server/tools)

Use **Save result** for replay. Pass the result JSON and method to `verify_scenario` on Mac or `beacon_verify_scenario` in a browser that supports connected tools. Both rerun the calculation and check the saved results and their inputs. The MCP and browser tools accept inline reports up to 512 KiB. The command-line replay commands and the browser's **Workspaces** page open full report files. [Scenario formats and examples](scenarios.md)

## Run the archived forecast study

Open **Models → Forecasts across three indicators** or **Forecast study** in the browser. Save the result as JSON and use its `input` object with the local `fit_forecast_study` tool. The browser offers **Save input JSON** for its `beacon_fit_forecast_study` tool. Both fit the provided archives offline and return the input checksum, method errors, range coverage, and source receipts. [Study and source files](reviews/multisource-forecast.md)

The **Monthly forecast workbench** offers **Save inputs JSON** for `fit_monthly_forecast` on Mac and `beacon_fit_monthly_forecast` in the browser. Both use the supplied workbench inputs and return the source coverage, comparison scores and input checksum. A local assistant with monitoring read access can run `monitor_fit_monthly_forecast` on selected saved source IDs and month ranges. [Workbench inputs and research results](reviews/monthly-workbench.md)

## Connect a command-line assistant

Open **Connections**, expand **Connect a command-line assistant (MCP)**, and copy the setup for the client you already use. Sign in inside that client with your usual account. BEACON starts as a local tool and needs no API key for this path. A new connection can use the sample data. Select a workspace or individual files when you want that assistant to use them.

```sh
beacon assistant setup codex
beacon assistant setup antigravity
beacon assistant setup claude-code
beacon assistant setup opencode
```

The command-line output contains `text` ready to copy, and guidance on where to use it. Adding `--db workspace.redb` gives the server read access to that workspace's dataset summaries and clearing inputs. Add `--sale-history` and `--fire-sale-scenario` to choose files for fitting. The setup expands these paths so the assistant can start the server from another directory.

| Client | Use the copied setup |
| --- | --- |
| Codex | Sign in with ChatGPT on an eligible plan. Run the copied command, then start a new client session. [Sign-in](https://learn.chatgpt.com/docs/auth?surface=cli) · [Codex MCP guide](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) |
| Antigravity CLI | Sign in with your Google account. Use Antigravity's MCP manager or merge the entry into the workspace's `.agents/mcp_config.json` or your global MCP configuration. [Sign-in](https://antigravity.google/docs/cli/install) · [Antigravity MCP guide](https://antigravity.google/docs/mcp?tab=cli) |
| Claude Code | Sign in to Claude Code with an eligible Claude plan. Run the command from the project where you want the local registration. [Claude plans](https://support.claude.com/en/articles/11145838-use-claude-code-with-your-pro-max-or-ultra-plan) · [Claude Code MCP guide](https://code.claude.com/docs/en/mcp) |
| OpenCode v2 | Use your configured OpenCode account or provider. Merge the `mcp.servers.beacon` entry into the project's `opencode.jsonc` or your user settings. [OpenCode providers](https://opencode.ai/docs/providers/) · [OpenCode local servers](https://opencode.ai/docs/mcp-servers/) |

Ask the assistant to use the public March 2023 study. It can discover the study in `list_datasets`, inspect its assumptions with `inspect_cutoff`, and run the baseline and France funding freeze through `run_clearing`. The tools return model cards, calculation summaries and input checksums. Use the desktop or command line to export full replay files.

Choose **Monitoring access** in the command-line assistant setup to allow reading the active workspace’s feed history. The separate **Refresh and change rules** choice also allows checking one official feed, setting its automatic refresh and changing its threshold.

```sh
beacon assistant setup codex --monitoring-db workspace.redb
beacon assistant setup codex --monitoring-db workspace.redb --allow-monitoring-changes
```

The five monitoring tools are `monitor_list`, `monitor_inspect`, `monitor_refresh`, `monitor_schedule` and `monitor_threshold`. Feed names and published units are public. Reading observations or local rules requires an existing workspace selected at setup. The direct inference connection offers calculation tools. Monitoring rules and refresh are available through the separate local connection.

Use `monitor_list_sources` and `monitor_source_as_of` to read a saved custom series in the selected monitoring workspace. With monitoring changes allowed, `monitor_refresh_source` can refresh a saved ID. Sources requiring a key can be refreshed in the app or CLI with a key for that request. The browser tool `beacon_preview_source` checks an explicitly supplied response offline and returns its coverage and response checksum. [Custom source setup](reviews/custom-sources.md)

Call `inspect_fed_borrowing` with a cutoff to check the built-in March 2023 releases. To inspect your own archive, launch `beacon mcp --fed-borrowing-archive ARCHIVE.json` and ask the tool to use the selected archive. With a saved funding report, `replay_liquidity` includes the nearest earlier sessions when you give it a scored trading date.

Give the local tool both `--funding-report` and `--fed-borrowing-archive` to run `compare_weekly_liquidity` offline. Provide a Wednesday to see all four scores, the Fed release time and the earlier fitting windows. The tool reports unavailable dates when a score could not be calculated. [Weekly comparison protocol](reviews/weekly-funding-protocol.md)

The setup contains the command and any local paths you selected. The assistant can call the defined BEACON tools, and its model provider can receive the returned summaries. The server uses only the paths declared at launch. [MCP protocol](https://modelcontextprotocol.io/specification/2026-07-28)

## Use a signed-in CLI from the browser

Use a current version of Google Chrome on the Mac where Codex is installed and signed in with ChatGPT. Open Terminal in the folder containing the unzipped BEACON 0.5.0 app and run the command below.

```sh
"$PWD/BEACON.app/Contents/MacOS/beacon" browser-companion
```

Open **Use Codex on this Mac** in the browser app's **Connections** tab. Enter the address and code from Terminal, select **Connect**, and allow local access if Chrome asks. Run a task such as “Run the March 2023 study with outside cash in France set to zero.” Expand **BEACON tool results** for the calculation and checksum. [Browser connections](https://bnelabs.github.io/beacon-rust/#connections) · [Chrome local access](https://developer.chrome.com/docs/modern-web-guidance/guides/security/local-network-access)

The companion listens on that Mac only. It shares the public study and built-in fitting data by default. To share a chosen workspace with Codex, launch the companion with `--db "/path/to/beacon.redb"`. To share fitting files, use `--sale-history` and optionally `--fire-sale-scenario`. Tasks and the tool results used to answer them go to your signed-in provider. Press **Control-C** in the Terminal window to stop the companion and expire the code.

An iPhone or Android browser can use the browser's HTTPS connectors. Its local address points to the phone itself. Antigravity CLI, Claude Code and OpenCode can already call BEACON tools when started directly from the Mac using the [command-line assistant setup](#connect-a-command-line-assistant).

## Choose your own model provider

Open **Connections** and choose OpenAI, Google Gemini, Hugging Face or an OpenAI-compatible server. Enter your key and select a model from the list or type its exact name. **List available models** retrieves the provider's names. **Save key in Keychain** stores your key locally for that address. For a custom server, use its HTTPS API address or an HTTP address on this Mac. [OpenAI model listing](https://developers.openai.com/api/reference/resources/models/methods/list) · [Google Gemini compatibility](https://ai.google.dev/gemini-api/docs/openai)

For Hugging Face, open **Models → Browse Hugging Face models** or select **Hugging Face** in **Connections**. Choose **Load public model list** to browse without a token. Filter by name, open a model card, and leave serving provider on **Automatic** or choose a listed provider with tool support. Paste a Hugging Face token with inference access when you want to run a task. The CLI accepts `HF_TOKEN`; `beacon assistant models --provider hugging-face --details` gives the public model links and available routes. To pin a route from the CLI, use `--model owner/model:provider`. [Catalogue fields](https://huggingface.co/docs/inference-providers/hub-api) · [Routing](https://huggingface.co/docs/inference-providers/en/routing) · [Tokens](https://huggingface.co/docs/hub/en/security-tokens)

Enter a model task, such as “Fit the sample price impact and tell me how it performed on later sales,” then select **Run task**. The provider receives the task and calculation summaries. Sample data is available from the start. You can explicitly allow access to your current workspace's dataset summaries or choose files for a fit. The technical details under each tool show the figures BEACON calculated. The task uses at most five provider requests and eight tool calls. [Function calling format](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create)

The command-line setup uses the same data choices. Provider keys stay in Keychain or in the running app.

A tool-capable model already served on your Mac can use the same workflow. Choose **OpenAI-compatible server** and give its local API address, such as `http://127.0.0.1:8080/v1`. Try the sample task and inspect the calculation receipt to check that the model calls tools. BEACON does not download or load model weights. [llama.cpp function calling](https://github.com/ggml-org/llama.cpp/blob/master/docs/function-calling.md)

## Connection reviews

The hosted `715fa2d` bundle ran both supported MCP versions and passed model listing, clearing, fitting and unknown-tool rejection through a simulated provider. The `dd40c25` bundle listed a model from a test provider on the M1 Air, ran the sample clearing tool with workspace access disabled, and showed USD 14 unpaid. [Model tool tests](https://github.com/bnelabs/beacon-rust/actions/runs/46422537649) · [Reviewed desktop bundle](https://github.com/bnelabs/beacon-rust/actions/runs/46427309982)

Reviewed `c926ebf` on 30 November 2026. The hosted bundle checked all four generated setups, including a selected file path with spaces and an apostrophe. The M1 Air model card opened the local trainer and verified a saved fit. The bundled CLI replayed the fit with networking denied. The Hugging Face public catalogue returned 84 tool-capable choices in both the app and CLI with the token and model fields initially empty. Authenticated requests to a Hugging Face inference provider remain to be tested. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46434763468)

The 0.2.0 bundle at `559da7a` passed the version, expanded model-card tool and fit details checks. On the M1 Air, the app browsed the 84-model public list, filtered by name and selected a reported serving provider without a token. The test checked the model-card link and provider selection. Hosted testing used simulated authenticated inference. [0.2.0 Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46441695618)

| Installed client | Local review result |
| --- | --- |
| Codex 0.171.0 | Opened BEACON with a one-process configuration and a fresh, signed-out profile. It discovered the two allowed tools and called clearing. The returned March 2023 stress result matched the published checksum. |
| Antigravity CLI 1.5.15 | `agy mcp add` and `agy mcp list` recorded BEACON as an enabled local tool server in an isolated profile. Agent Client Protocol (ACP) initialization worked. Starting a session with an empty account stopped before the server launched. [Antigravity setup](https://antigravity.google/docs/mcp#antigravity-cli) |
| Claude Code 2.1.316 | Registered the generated command in a temporary configuration and reported the BEACON stdio server connected. |
| OpenCode 2.2.6 | Read the local registration from both user and project configuration. A new offline ACP session launched BEACON when the client supplied it. The standalone status list was empty. [OpenCode MCP setup](https://opencode.ai/docs/mcp-servers/) · [ACP session setup](https://agentclientprotocol.com/protocol/v1/session-setup) |

The WebAssembly app uses the companion on the same machine for browser pairing. The hosted browser test exercised deliberate connection and task submission, the local access code, and saving a calculation result. The Apple Silicon hosted test used a Codex fixture that called the actual BEACON tool server, rejected requests from unapproved origins, and returned the March 2023 stress result with its checksum. On an M1 Air, Chrome loaded the public site, paired with the fresh 0.5.0 archive and received the same calculation through the test CLI. The installed Codex also called the actual tool offline. A live request through an existing subscription remains to be verified. [Browser deployment and tests](https://github.com/bnelabs/beacon-rust/actions/runs/46480181367) · [Packaged companion checks](https://github.com/bnelabs/beacon-rust/actions/runs/46479611167)

| Step | Review required |
| --- | --- |
| Run and fit models from a local assistant | Check each client's setup format, tool discovery, selected data scope, replies to out-of-scope calls and exact replay. Verify local protocol calls and record any account-dependent checks separately. |
| Choose an inference provider | Let the user choose their own provider, model and key. Verify model selection and a full tool call with a simulated provider, then verify a live account when the user enables it. Prompt and job limits should be visible. Store credentials in macOS Keychain. |
| Review the native workflow | Check keyboard navigation, clear labels, and readable result and progress views on Apple Silicon. Show a quiet activity indicator when duration is unknown and a count when the app can measure progress. [Apple progress guidance](https://developer.apple.com/design/human-interface-guidelines/progress-indicators) |

## Inspect liquidity with a local assistant

Add `--allow-public-funding` to the BEACON MCP command in your client's configuration. The `fit_liquidity` tool downloads the selected official history from the New York Fed, European Central Bank or Bank of England. Ask for a trading date to receive the score, funding signals and historical comparisons. Use `us`, `euro_area` and `united_kingdom` as market names. In the browser, connected tools can run `beacon_fit_funding` on the same public sources. The browser returns both the collection time of the Bank of England copy and the time it received that copy.

For offline work, give the command `--funding-report funding-report.json`. The `replay_liquidity` tool checks that specific saved report and returns its coverage, historical checks and any selected trading date.

From the same saved report, call `test_funding_shock` with `market`, `day`, `widening_bps` and `volume_drop_percent`. Set `all_three` to `true` to change all three sessions. In a browser that supports the local tools, `beacon_test_funding_shock` reads the funding report in the selected workspace. Each route returns the observed, single-change and combined scores with one alert level. [Method and actual scores](reviews/funding-shock.md)

For the US comparison, include `us` in `markets` and set `include_us_repo_balances` to `true`. The fit returns the two OFR source receipts, matched historical checks, and the two scores for the selected date. Replay returns the same comparison from an exported report. Read the card with `describe_models` and ID `us-repo-funding-forest`. [Repo balance study](reviews/repo-funding-model.md)

Current reports include three-session matching and an isolation forest. `fit_liquidity` and `replay_liquidity` give matched alert counts, the sessions behind a requested date, the earlier periods that set alert levels, and the changes in the forest score when each input is held at its typical level. Read the forest card with `describe_models` using `id: funding-isolation-forest`. [Three-session study](reviews/funding-patterns.md) · [Isolation forest review](reviews/funding-isolation-forest.md)

Set `use_available_markets` to `true` to allow a fit from complete markets during a source failure. The result gives the inputs used, the original requested coverage and the source issues. The command line offers the same choice through `beacon liquidity fit --use-available-markets`. The default requires every requested batch.

For BEA output and income, `monitor_gdp_history` reads the selected monitoring workspace. Give it a `quarter` such as `2024Q1` and an optional `known_by` date or UTC timestamp. Set `local_receipt` to use the receipt clock. The `monitor_refresh_gdp_history` tool fetches the fixed BEA workbook if the connection has `--allow-monitoring-changes`. [Workbook checks and sample cutoffs](reviews/bea-output-and-income.md)

```sh
beacon mcp --allow-public-funding --funding-report funding-report.json
```

The full portable report is available through `beacon liquidity fit` or **Export result** in the workbench. [Model and source review](reviews/liquidity-stress.md)

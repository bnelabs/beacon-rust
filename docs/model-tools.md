# Model tools and assistant connections

Open **Models** to see what you can fit locally and read the cards for the original forecast models. Each card gives its job, training inputs, evaluation, limits, version and hardware use. The price-impact card opens the trainer or checks an exported fit and shows its own data and scores. [Model-card guidance](https://huggingface.co/docs/hub/en/model-cards) · [Apple Silicon compute review](reviews/apple-silicon-compute.md)

## Fit how sales change prices

Open **Scenarios**, choose **Fit price impact**, and select **Fit the sample prices**. The result shows how much the model expects the price to fall for each unit sold. It also shows the average price error on later sales for three methods. Export the fit as JSON. To use it, choose **Forced sales (fire sales)**, select **Run with saved price fit**, and open the scenario and fit files.

For your own data, start with the [sale history format](../fixtures/fire-sale/calibration.json). Record the sale time, the time its details became known, the number of units sold, the observed price and a reference price that accounts for market movements outside the sale. Give the reference source and choose the fit and check dates before fitting. Earlier records received after the fitting date stay out of the fit. The later check uses records known by its own cutoff. The report includes all observations and settings required for replay.

The fit limits the effect of unusually large errors (Huber loss) and compares it with ordinary least squares and assuming sales have no effect. It fits the same linear relationship used by the forced-sale model. Applying a fit requires the same asset, currency and data kind as the scenario. The later check must keep prices positive and perform at least as well as assuming no impact. The result preserves the exact fit used in the scenario file. A fit from a small sample provides an estimate for those inputs and dates. Studies have found that price impact can change with trade size and market conditions. The next comparison should test nonlinear curves on independent time windows and record where simpler models perform better. [Contagion Accounting](https://www.bis.org/publ/work908.htm) · [Evidence on linear and square-root price impact](https://arxiv.org/abs/1811.05230)

```sh
beacon scenario fit-price-impact > price-fit.json
beacon scenario replay-price-fit price-fit.json
beacon scenario fire-sale --price-fit price-fit.json > scenario-result.json
beacon scenario replay-fire-sale scenario-result.json
```

## Connect a command-line assistant

Open **Connections**, expand **Connect a command-line assistant (MCP)**, and copy the setup for your tool. The setup starts the bundled BEACON executable as a local Model Context Protocol server. A new connection can use the sample data. Select a workspace or individual files only when you want them available to that assistant.

```sh
beacon assistant setup codex
beacon assistant setup antigravity
beacon assistant setup claude-code
beacon assistant setup opencode
```

The command-line output contains `text` ready to copy, and guidance on where to use it. Adding `--db workspace.redb` gives the server read access to that workspace's dataset summaries and clearing inputs. Add `--sale-history` and `--fire-sale-scenario` to choose files for fitting. The setup expands these paths so the assistant can start the server from another directory.

| Client | Use the copied setup |
| --- | --- |
| Codex | Run the command to register BEACON as a local server. [Codex MCP guide](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) |
| Antigravity CLI | Merge the `mcpServers.beacon` entry into Antigravity's MCP configuration. [Antigravity MCP guide](https://antigravity.google/docs/mcp?tab=cli) |
| Claude Code | Run the command from the project you use. It registers the tool in the user's local scope for that project. [Claude Code MCP guide](https://code.claude.com/docs/en/mcp) |
| OpenCode v2 | Merge the `mcp.servers.beacon` entry into your user settings. [OpenCode local servers](https://opencode.ai/docs/mcp-servers/) |

Ask the connected assistant to run the three-bank example before and after the revision, or fit the sample price impact and run the fitted fire-sale case. The tools return actual calculation summaries and digests. Use the desktop or command line to export the full replay files.

The setup contains the command and any local paths you selected. The assistant can call the defined BEACON tools, and its model provider can receive the returned summaries. The server uses only the paths declared at launch. [MCP protocol](https://modelcontextprotocol.io/specification/2026-07-28)

## Choose your own model provider

Open **Connections** and choose OpenAI, Google Gemini, Hugging Face or an OpenAI-compatible server. Enter your key and select a model from the list or type its exact name. **List available models** retrieves the provider's names. **Save key in Keychain** stores your key locally for that address. For a custom server, use its HTTPS API address or an HTTP address on this Mac. [OpenAI model listing](https://developers.openai.com/api/reference/resources/models/methods/list) · [Google Gemini compatibility](https://ai.google.dev/gemini-api/docs/openai)

Hugging Face offers a public model list. BEACON shows the models with at least one available provider that reports tool support. A task needs a Hugging Face token with permission to make inference calls. A model name can include a specific provider suffix if you want to choose the serving provider. In the CLI, use `beacon assistant models --provider hugging-face` to see the list. The CLI accepts `HF_TOKEN` when you choose Hugging Face. [Model catalogue fields](https://huggingface.co/docs/inference-providers/hub-api) · [Tokens](https://huggingface.co/docs/hub/en/security-tokens) · [Hugging Face tool calling](https://huggingface.co/docs/inference-providers/guides/function-calling)

Enter a model task, such as “Fit the sample price impact and tell me how it performed on later sales,” then select **Run task**. The provider receives the task and calculation summaries. Sample data is available from the start. You can explicitly allow access to your current workspace's dataset summaries or choose files for a fit. The technical details under each tool show the figures BEACON calculated. The task uses at most five provider requests and eight tool calls. [Function calling format](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create)

The command-line setup uses the same data choices. Provider keys stay in Keychain or in the running app.

## Connection reviews

The hosted `715fa2d` bundle ran both supported MCP versions and passed model listing, clearing, fitting and unknown-tool rejection through a simulated provider. The `dd40c25` bundle listed a model from a test provider on the M1 Air, ran the sample clearing tool with workspace access disabled, and showed USD 14 unpaid. [Model tool tests](https://github.com/bnelabs/beacon-rust/actions/runs/46422537649) · [Reviewed desktop bundle](https://github.com/bnelabs/beacon-rust/actions/runs/46427309982)

Reviewed `c926ebf` on 30 November 2026. The hosted bundle checked all four generated setups, including a selected file path with spaces and an apostrophe. The M1 Air model card opened the local trainer and verified a saved fit. The bundled CLI replayed the fit with networking denied. The Hugging Face public catalogue returned 84 tool-capable choices in both the app and CLI with the token and model fields initially empty. Authenticated requests to a Hugging Face inference provider remain to be tested. [Hosted Apple Silicon run](https://github.com/bnelabs/beacon-rust/actions/runs/46434763468)

| Installed client | Local review result |
| --- | --- |
| Codex 0.171.0 | Loaded the BEACON command and arguments from a one-process configuration override. |
| Antigravity CLI 1.5.15 | The generated entry matched the published workspace configuration. The installed `mcp list` command did not show the entry from the isolated project. Interactive discovery remains open. |
| Claude Code 2.1.316 | Registered the generated command in a temporary configuration and reported the BEACON stdio server connected. |
| OpenCode 2.2.6 | The generated entry matched the published v2 format. The isolated standalone client's list returned no configured servers. Actual discovery remains open. |

| Step | Review required |
| --- | --- |
| Run and fit models from a local assistant | Check each client's setup format, tool discovery, selected data scope, replies to out-of-scope calls and exact replay. Verify local protocol calls and record any account-dependent checks separately. |
| Choose an inference provider | Let the user choose their own provider, model and key. Verify model selection and a full tool call with a simulated provider, then verify a live account when the user enables it. Prompt and job limits should be visible. Store credentials in macOS Keychain. |
| Review the native workflow | Check keyboard navigation, clear labels, and readable result and progress views on Apple Silicon. Show a quiet activity indicator when duration is unknown and a count when the app can measure progress. [Apple progress guidance](https://developer.apple.com/design/human-interface-guidelines/progress-indicators) |

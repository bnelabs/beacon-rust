# Model tools and assistant connections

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

## Connect Codex or Antigravity

Start with the sample data. Replace the executable path with the one inside your BEACON app. Codex can register it as a local tool server. This uses your existing Codex connection. [Codex MCP setup](https://learn.chatgpt.com/docs/extend/mcp?surface=cli)

```sh
codex mcp add beacon -- /path/to/BEACON.app/Contents/MacOS/beacon mcp
```

Use Antigravity's **MCP** manager or add the equivalent command to its MCP configuration. [Antigravity MCP setup](https://antigravity.google/docs/mcp?tab=cli)

```json
{
  "mcpServers": {
    "beacon": {
      "command": "/path/to/BEACON.app/Contents/MacOS/beacon",
      "args": ["mcp"]
    }
  }
}
```

Ask the connected assistant to run the three-bank example before and after the revision, or fit the sample price impact and run the fitted fire-sale case. The tools return actual calculation summaries and digests. Use the desktop or command line to export the full replay files.

To share a particular workspace, add `--db /path/to/workspace.redb` before `mcp`. To provide inputs for fitting, add `--sale-history` with a specific sale history and `--fire-sale-scenario` with a specific scenario after `mcp`. The tools can read those selected inputs and return summaries. They accept neither file paths from assistants nor general commands.

## Choose your own model provider

Open **Connections** and choose OpenAI, Google Gemini or an OpenAI-compatible server. Enter your key and select a model from the list or type its exact name. **List available models** retrieves the provider's names. **Save key in Keychain** stores your key locally for that address. For a custom server, use its HTTPS API address or an HTTP address on this Mac. [OpenAI model listing](https://developers.openai.com/api/reference/resources/models/methods/list) · [Google Gemini compatibility](https://ai.google.dev/gemini-api/docs/openai)

Enter a model task, such as “Fit the sample price impact and tell me how it performed on later sales,” then select **Run task**. The provider receives the task and calculation summaries. Sample data is available from the start. You can explicitly allow access to your current workspace's dataset summaries or choose files for a fit. The technical details under each tool show the figures BEACON calculated. The task uses at most five provider requests and eight tool calls. [Function calling format](https://developers.openai.com/api/reference/resources/chat/subresources/completions/methods/create)

Use **Connect Codex or Antigravity** to copy setup for the same data scope instead. Provider keys stay in Keychain or in the running app. The copied setup contains the command and selected local file paths.

## Connection reviews

The hosted `715fa2d` bundle ran both supported MCP versions and passed model listing, clearing, fitting and unknown-tool rejection through a simulated provider. The M1 Air desktop fit the synthetic price history and displayed a USD 0.3929 average error on later sales, versus USD 2.9333 for a standard fit and USD 2.7500 when assuming sales had no effect. The later `dd40c25` bundle listed a model from a test provider on the same Mac, ran the sample clearing tool with workspace access disabled, and showed USD 14 unpaid. Real model-provider accounts and the two external command-line clients still need end-to-end review. [Model tool tests](https://github.com/bnelabs/beacon-rust/actions/runs/46422537649) · [Reviewed desktop bundle](https://github.com/bnelabs/beacon-rust/actions/runs/46427309982)

| Step | Review required |
| --- | --- |
| Run and fit models from a local assistant | Use one explicitly selected workspace. Check tool discovery, read and write permissions, blocked out-of-scope actions, job state, and exact replay. Test with a local protocol client. Record separate live checks for Codex and Antigravity. |
| Choose an inference provider | Let the user choose their own provider, model and key. Verify model selection and a full tool call with a simulated provider, then verify a live account when the user enables it. Prompt and job limits should be visible. Store credentials in macOS Keychain. |
| Review the native workflow | Check keyboard navigation, clear labels, and readable result and progress views on Apple Silicon. Show a quiet activity indicator when duration is unknown and a count when the app can measure progress. [Apple progress guidance](https://developer.apple.com/design/human-interface-guidelines/progress-indicators) |

Codex and Antigravity can both connect as clients to a local BEACON process using the Model Context Protocol (MCP). The connection can run selected BEACON tools and read their results while the model calculations stay in the Rust application. Document which results the assistant can read. The assistant's provider may receive those results through the client it is connected to. [MCP protocol](https://modelcontextprotocol.io/specification/2026-07-28) · [OpenAI Codex connection setup](https://learn.chatgpt.com/docs/extend/mcp?surface=cli) · [Google Antigravity connection setup](https://antigravity.google/docs/mcp?tab=cli)

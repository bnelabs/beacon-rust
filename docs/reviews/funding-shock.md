# How the fitted model responds to a funding shock

The funding workbench fits 128 isolation trees for each eligible market and training window. Each tree draws 128 earlier patterns, with five or six funding signals per session over three sessions. A later pattern scores as more unusual when the trees separate it from the fitting data in fewer steps. A separate earlier period sets that window's alert level. [Training and matched historical checks](funding-isolation-forest.md) · [Isolation forest paper](https://doi.org/10.1145/2133360.2133363)

## Run a check

Open **Train liquidity models**, choose a market and train or load a saved funding report. In the **Isolation forest** view choose a date with a score, then open **Test a funding shock**. Increase the borrowing premium in basis points and reduce the reported trading volume by a percentage. Apply the changes to the selected session or to all three sessions. See the original score, the score for each change alone, and the score for both changes. Use the map checkbox to alternate between observed and changed conditions.

The premium is the secured repo rate minus the federal funds rate in the US, the overnight rate minus the central bank deposit rate in the euro area, and the sterling overnight rate minus Bank Rate in the UK. The volume input measures the gap from the earlier trading median. The shock reduces the observed volume as a proportion and recomputes that gap using the same median. Both changes apply to the selected model inputs. The earlier fitted trees, threshold and other inputs stay fixed. The export records the affected sessions and before-and-after input values. [New York Fed methodology](https://www.newyorkfed.org/markets/reference-rates/additional-information-about-reference-rates) · [Provider units and coverage](funding-isolation-forest.md)

This check shows how the model responds to the inputs you change. A larger shock can reach the outermost splits and produce the same score as a smaller one. The historical scores use collected copies of official data, which may contain corrections. The separate forecast review sets the criteria for advance warning. [Forecast evidence](forecast-evidence.md)

```sh
beacon liquidity shock us-funding.json --market us --day 2019-09-13 \
  --widening-bps 25 --volume-drop-percent 30 --all-three > shock.json
```

The Mac assistant tool is `test_funding_shock`. Start the connection with an approved `--funding-report`. In the browser, use `beacon_test_funding_shock` on a funding report already opened in the selected workspace. The reply includes the saved input checksum, earlier fitting and threshold dates, and the four scores. [Connect an assistant](../model-tools.md)

## Verification rules

Use the current official New York Fed history through October 2026. Check 13 September 2019 before the documented repo squeeze and 17 September during it. On each date, compare no change and a 25 basis point premium increase with a 30 percent trade volume reduction, first on the final session and then across all three sessions. Require the observed score and alert level to match the original report exactly, the first affected session to come after the threshold period, and the transformed inputs to match the requested units. At least one changed score must differ from the observed score. Record all four readings on each date, including misses. [Episode dates](funding-patterns.md#dates-and-evidence)

## Results from official trading history

All four checks reproduced the original score and the alert level of 0.6538. Running with both changes set to zero reproduced the observed result throughout. The checks used fitting data through 6 June 2019 and set the alert level with data through 28 August 2019. [Hosted official data, calculations and report](https://github.com/bnelabs/beacon-rust/actions/runs/46635076941#artifacts)

| Trading date and duration | Observed | Higher premium | Lower volume | Both changes |
| --- | ---: | ---: | ---: | ---: |
| 13 September, last session | 0.5733 | 0.6003 | 0.5777 | 0.6049 |
| 13 September, all three | 0.5733 | 0.6520 | 0.6035 | **0.6812** |
| 17 September, last session | 0.7079 | 0.7079 | 0.7138 | 0.7138 |
| 17 September, all three | 0.7079 | 0.7401 | 0.7330 | 0.7631 |

On September 13, each three-session change on its own stayed below the alert level. Together they passed it. Applying the same changes to only the final session stayed below it. On September 17, the observed data were already above the level. Raising the premium for only that session produced the same score. These results support using the check to inspect how the fitted model responds to combined changes and their duration.

The fresh Apple Silicon 0.27.0 bundle and the WebAssembly engine reproduced all four reports on the M1 Air with networking denied. The Mac tool connection returned the same three-session check as the CLI. The first offline Mac CLI check took about one second. The next three took about 0.35 seconds each, including opening and replaying the saved funding report. [Apple Silicon suite](https://github.com/bnelabs/beacon-rust/actions/runs/46638725905)

The browser review collected the official data and checked the same result through Chromium and its assistant tool. The iPhone WebKit and Pixel Chromium profiles opened the saved report, restarted offline, calculated the shock and exported the same four scores. The check also confirmed that the market and duration labels fit their controls. The deployed WebAssembly engine reproduced the full Mac report at the same input checksum. [Browser tests and screenshots](https://github.com/bnelabs/beacon-rust/actions/runs/46642117007) · [Open liquidity training](https://bnelabs.github.io/beacon-rust/#training)

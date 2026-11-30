# First-run desktop review

The first bundle opened directly into clearing and placed the main calculation below the observations table and network details. A new user had to know that the CSV import starts from a dataset settings file. This was checked in a clean workspace on the M1 Air before changing the layout.

| Task | What to check in a fresh bundle |
| --- | --- |
| Start without setup | The Guide opens the March 2023 banking study with 90 public BIS claims across ten banking systems. Both runs work without a network or provider setup. |
| Compare two assumptions | Run the baseline and confirm every balance settles. Run the France funding freeze and check that eight systems fall short, with USD 154.72 billion unpaid in the model. Both reports must carry the same input checksum. |
| Check when records became available | Open the receipt for the March 2023 network. Enter a cutoff before the November 2026 pinned receipt and confirm the data is unavailable. Restore the study cutoff to see the network again. |
| Save and check a result | Find Save report near the result. Check that the report, workbook, JSON and CSV are present and the JSON can replay. Open the exact cutoff, solver check and payment network in the detail controls. |
| Try importing | Save the starter files and use the file picker to select the settings file beside its two CSVs. Confirm the app explains how to recover from a wrong file or a date before receipt. |
| Find the next workflow | Check that Monitoring, Scenarios, Jobs, Workspace and Connections describe what you can do and point to a first action. Provider, model and data sharing start unselected. |
| Read and use the controls | Check the short path at normal and minimum window size, keyboard focus, cutoff label, and simple progress text during work. Quit the review instance when finished. |

Keep this walkthrough when reviewing a new desktop workflow. Check the default screen and the first action, a real result and a recovery path. Keep full dates, units, sources and solver details within reach for reviewers.

## Results on the M1 Air

Reviewed the bundle at `dd40c25` on 30 November 2026. It opened directly to the Guide. Tab reached the navigation, and the cutoff field announced its label. The sample ran at both cutoffs and showed USD 14 and USD 4 unpaid. The report created from the revised result contained all four files. Its JSON replayed with networking denied and returned the same USD 4 unpaid in three rounds with no remaining error. The calculation and verification controls exposed the solver, exact cutoff and input checksum. [Hosted build and checks](https://github.com/bnelabs/beacon-rust/actions/runs/46427309982)

The native file picker saved the starter data and could immediately import it. A missing CSV produced a raw file error during the review. The next build passed both missing-file cases on hosted CI. The M1 Air review at `c926ebf` confirmed that the app named the missing file, told the user where it belongs and left the import action ready for another attempt. The normal-size review also verified the exact consumer price series search and the model card's link to its fitting workflow. The `dd40c25` app opened in 572 ms and settled at about 170 MiB on the M1 Air with an empty workspace. [Import recovery tests](https://github.com/bnelabs/beacon-rust/actions/runs/46430533947) · [Latest native review build](https://github.com/bnelabs/beacon-rust/actions/runs/46434763468)

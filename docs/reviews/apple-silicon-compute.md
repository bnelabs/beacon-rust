# Apple Silicon compute review

The clearing engine follows payment links and checks how much each institution can settle. The price-impact fit estimates one coefficient from at most 4,000 receipts. These paths use double-precision arithmetic on the CPU. On the hosted Apple Silicon runner, a 200-institution, three-layer clearing run took a median 0.649 ms. The 200-institution, 20-asset forced-sale run and its baseline together took a median 0.753 ms. There is no measured accelerator gain for either path. [Benchmark and fixtures](https://github.com/bnelabs/beacon-rust/actions/runs/46430533947) · [Scenario depth review](scenario-depth.md)

| Workload | Compute choice and evidence |
| --- | --- |
| Clearing, forced sales and small fits | Keep CPU double precision and exact replay for the verified workflows. Record the result and the solver's remaining error. |
| Larger forecast training | Test a dense batch from a migrated model on the M1 Air against its CPU implementation. Metal Performance Shaders Graph supports training operations and is a candidate for higher throughput when the full training step benefits. [Apple’s training example](https://developer.apple.com/documentation/MetalPerformanceShadersGraph/training-a-neural-network-using-mps-graph) |
| Local forecast prediction | Test a verified Core ML model with CPU only, CPU plus GPU and CPU plus Neural Engine allowed. A configuration permits devices. The compiler and runtime choose where supported work executes. Check actual placement and use the CPU path where conversion or parity fails. [Core ML compute settings](https://developer.apple.com/documentation/coreml/mlcomputeunits) · [Core ML compute plan](https://developer.apple.com/documentation/coreml/mlcomputeplan) |
| Hosted assistant models | The chosen provider serves the language model. Native BEACON calculations still run locally and return a calculation summary. |

Use the same input digest, settings and later evaluation data in every hardware comparison. Compare latency including load and transfer, peak memory, and output differences that could change a result or alert. Record the device, chosen settings, and actual placement in the model card before enabling a faster path. The currently verified Rust models use the CPU. [Model inventory and setup](../model-tools.md) · [Forecast evidence gate](forecast-evidence.md)

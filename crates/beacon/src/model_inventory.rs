use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Availability {
    FitLocally,
    OriginalReference,
}

impl Availability {
    #[cfg(target_os = "macos")]
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::FitLocally => "Fit in BEACON",
            Self::OriginalReference => "Original model under review",
        }
    }
}

#[derive(Debug, Serialize)]
pub(crate) struct Card {
    pub id: &'static str,
    pub name: &'static str,
    pub availability: Availability,
    pub version: &'static str,
    pub purpose: &'static str,
    pub method: &'static str,
    pub training_data: &'static str,
    pub evaluation: &'static str,
    pub limitations: &'static str,
    pub compute: &'static str,
    pub reference: &'static str,
}

const ORIGINAL_ENCODERS: &str = "https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/engine/models.py";
const ORIGINAL_BASELINE: &str = "BEACON 6.2.4";

pub(crate) const CARDS: &[Card] = &[
    Card {
        id: "funding-neighbors",
        name: "Liquidity stress across funding markets",
        availability: Availability::FitLocally,
        version: beacon_core::liquidity::PATTERN_RECIPE,
        purpose: "Recognize unusual combinations in daily overnight borrowing rates and trading activity.",
        method: "Learns typical levels and variation from earlier data, then compares each session or three-session pattern with its eight closest historical matches (nearest neighbors).",
        training_data: "Official New York Fed repo and bank funding data, ECB overnight funding and deposit rates, and Bank of England sterling overnight trades and policy rates. Fits on 252 earlier sessions and sets the alert level on 60 other earlier sessions.",
        evaluation: "Review documented stress episodes. See the closest dates behind a single-session score, or compare a three-session pattern with a single-session model fitted and checked on the same dates.",
        limitations: "Covers three wholesale funding markets. Historical values can include revisions. Scores describe funding conditions at market level.",
        compute: "CPU on Apple Silicon or in a browser worker using WebAssembly. Replays offline from a saved report.",
        reference: "https://bnelabs.github.io/beacon-rust/#liquidity",
    },
    Card {
        id: "funding-isolation-forest",
        name: "Unusual funding patterns (isolation forest)",
        availability: Availability::FitLocally,
        version: beacon_core::liquidity::isolation::RECIPE,
        purpose: "Flag unusual combinations of borrowing costs, trading activity and participation across three trading sessions.",
        method: "Fits 128 trees to samples of earlier three-session patterns. A combination ranks as more unusual when fewer splits separate it from the earlier patterns.",
        training_data: "Six US funding signals or five euro-area or sterling signals per session. The fitting and alert-setting periods end before all three sessions being checked.",
        evaluation: "Compare all three detectors on matching historical dates. For any forest score, inspect how it changes when each signal is reset to its earlier typical level.",
        limitations: "Historical research for US, euro-area and sterling wholesale funding. Scores describe unusual activity after publication. The sources can include corrections.",
        compute: "CPU on Apple Silicon or in a browser worker using WebAssembly. The saved report replays offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/funding-isolation-forest.md",
    },
    Card {
        id: "us-repo-funding-forest",
        name: "US funding forest with repo balances",
        availability: Availability::FitLocally,
        version: beacon_core::liquidity::repo::RECIPE,
        purpose: "Check whether changes in outstanding repo balances help identify unusual US funding sessions.",
        method: "Fits two sets of isolation trees on the same three-session windows. One set adds two balance signals to the six signals for rates and trades.",
        training_data: "New York Fed funding data and preliminary repo balances from the US Office of Financial Research. Uses earlier periods to fit each forest and set its alert level.",
        evaluation: "Compare matched historical scores and flags around documented events. Inspect how holding one signal at its earlier typical level changes a score.",
        limitations: "Research on two maturity groups in one US repo venue. Historical source copies can include corrections. Scores describe conditions after publication.",
        compute: "CPU on Apple Silicon or in a WebAssembly worker. The report includes both repo source receipts and replays offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/repo-funding-model.md",
    },
    Card {
        id: "weekly-us-funding",
        name: "Weekly US funding comparison",
        availability: Availability::FitLocally,
        version: beacon_core::liquidity::weekly::RECIPE,
        purpose: "Check what Fed borrowing adds to a weekly review of wholesale funding stress.",
        method: "Compare a market rate rule, a borrowing rule and two models using similar earlier weeks (nearest neighbors).",
        training_data: "Six signals from US overnight rates and trading volume, and one signal from dated Federal Reserve primary credit releases. Fit on 52 earlier weeks, then set alert levels using another 26 weeks.",
        evaluation: "Use the same weeks for each method. Show data gaps, alert times, and comparisons around documented episodes.",
        limitations: "A retrospective US study. The collected market series can include revisions. A separate evaluation is needed for predictions and advance warnings.",
        compute: "CPU on Apple Silicon or in a WebAssembly worker. The input and score report can replay offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/weekly-funding-protocol.md",
    },
    Card {
        id: "three-indicator-study",
        name: "Forecasts across three indicators",
        availability: Availability::FitLocally,
        version: beacon_core::outlook::RECIPE,
        purpose: "Check one- and three-month growth forecasts for industrial production, housing starts and payroll employment.",
        method: "Finds twelve months with comparable earlier conditions, using six growth signals from three archived sources.",
        training_data: "Monthly data archives from the Federal Reserve Bank of Philadelphia. Each fit uses the earlier results available at the time.",
        evaluation: "Compares five rules on identical later dates and reports point errors, coverage, widths, exclusions and paired uncertainty.",
        limitations: "Research study on archived US indicators. Operational forecasts require a sealed later comparison.",
        compute: "CPU. Workbooks are read locally or collected from their publisher. Saved reports verify offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/multisource-forecast.md",
    },
    Card {
        id: "monthly-tree-workbench",
        name: "Monthly forecast workbench",
        availability: Availability::FitLocally,
        version: beacon_core::outlook::monthly::RECIPE,
        purpose: "Combine several dated feeds to estimate one month's change and check how well the estimate held up.",
        method: "Fits small decision trees in sequence. Each tree corrects some of the errors left by the preceding trees.",
        training_data: "Choose a target and companion feeds, or use the archived US payroll, production and housing releases.",
        evaluation: "Shows source coverage, matched forecast dates, error, range coverage and same-date comparisons.",
        limitations: "Research comparison on monthly changes. Saved sources enter a fit only after their local receipt and certification.",
        compute: "CPU on Mac and in a WebAssembly worker. The report includes the input and replays offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/monthly-workbench.md",
    },
    Card {
        id: "price-impact",
        name: "Price change from selling",
        availability: Availability::FitLocally,
        version: beacon_core::calibration::METHOD,
        purpose: "Set the price-impact assumption for a forced-sale scenario. Use trade receipts to estimate how far the price of one asset falls as more units are sold.",
        method: "Fits one slope, gives unusual observations less weight (Huber loss), and compares the fit with a standard fit and a no-change baseline.",
        training_data: "Sales of one asset in one currency, with units sold, a reference price, a trading price, an event time and a receipt time. You choose the dates that end fitting and evaluation.",
        evaluation: "In the fictional sample, average error on later sales was USD 0.3929. The standard fit gave USD 2.9333 and the no-change baseline gave USD 2.7500. Each saved fit records its own scores and data checksum.",
        limitations: "The effect is assumed to rise in proportion to units sold. Use comparable trades and review the largest sale in the fitted data. The sample result measures performance on fictional prices.",
        compute: "CPU, double precision. Fits run locally and work offline.",
        reference: "https://github.com/bnelabs/beacon-rust/blob/main/docs/scenarios.md",
    },
    Card {
        id: "temporal-attention",
        name: "Time-series forecast with attention",
        availability: Availability::OriginalReference,
        version: ORIGINAL_BASELINE,
        purpose: "Forecast a financial series from recent observations by learning which earlier values matter most.",
        method: "The source defines a temporal-attention encoder (Transformer). Original runs depend on their saved settings, input features and weights.",
        training_data: "Ordered time-series windows. A reproducible Rust run needs the exact series, revisions, preprocessing and date splits.",
        evaluation: "The original forecast evidence is available for review. Each restored model needs a comparison with last value and a simple model on later dates.",
        limitations: "A time-series dependency describes how observations move together. Measures of who owes whom come from the exposure data.",
        compute: "Original PyTorch model. A Rust training and prediction path with recorded hardware use remains under review.",
        reference: ORIGINAL_ENCODERS,
    },
    Card {
        id: "lstm-forecast",
        name: "Time-series forecast with memory (LSTM)",
        availability: Availability::OriginalReference,
        version: ORIGINAL_BASELINE,
        purpose: "Forecast financial series with a model that updates its internal state as it reads each observation.",
        method: "The source defines a recurrent forecast model (LSTM) with a learned memory across ordered inputs.",
        training_data: "Ordered windows of observed numeric data with known availability dates. Match the original scaling and series definitions when checking migration.",
        evaluation: "Replaying the original outputs and comparing Rust forecasts with simple baselines are separate checks. New results need later, untrained dates.",
        limitations: "The forecast depends on the choice of lookback, inputs and data stability. A new run needs per-series accuracy and uncertainty checks.",
        compute: "Original PyTorch model. Metal training and Core ML prediction are candidates after a CPU comparison.",
        reference: ORIGINAL_ENCODERS,
    },
    Card {
        id: "multi-source-forecast",
        name: "Forecast across sources and time scales",
        availability: Availability::OriginalReference,
        version: ORIGINAL_BASELINE,
        purpose: "Use several series with different release schedules to forecast financial conditions.",
        method: "The original trainer assembles per-source windows for a temporal model. Match the model actually fitted to each job's recorded architecture.",
        training_data: "Source-labelled observations, exact availability times and the training and evaluation split. Feature scaling must come from training data.",
        evaluation: "Use the archived results to check migration. A Rust model needs an untouched later period and error reported by series and forecast horizon.",
        limitations: "A broad early-warning claim requires consistent performance across several series. Some older job labels recorded a model name different from the model actually fitted.",
        compute: "Original PyTorch workflow. Batches of dense training are a GPU candidate once the inputs and comparisons are ready.",
        reference: "https://github.com/bnelabs/beacon/blob/2a7c4896cbcb3d2a79b79118d3e76038d3ae51e8/backend/modules/engine/multi_scale_trainer.py",
    },
];

pub(crate) fn card(id: &str) -> Option<&'static Card> {
    CARDS.iter().find(|card| card.id == id)
}

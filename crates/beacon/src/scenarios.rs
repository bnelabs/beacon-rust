use std::path::Path;

use anyhow::Result;
use beacon_core::calibration;
use beacon_core::layered::{LayeredInput, LayeredRun, Settings};
use beacon_core::portfolio;
use beacon_core::scenario;

use crate::store::read_bounded;

pub(crate) fn run_case(path: &Path) -> Result<scenario::Report> {
    Ok(read_case(path)?.run()?)
}

pub(crate) fn read_case(path: &Path) -> Result<scenario::Case> {
    Ok(serde_json::from_slice(&read_bounded(
        path,
        16 * 1024 * 1024,
    )?)?)
}

pub fn clear_layers(input: Option<&Path>, max_iterations: Option<u32>) -> Result<LayeredRun> {
    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => LayeredInput::example()?,
    };
    let mut settings = Settings::default();
    if let Some(limit) = max_iterations {
        settings.max_iterations = limit;
    }
    Ok(LayeredRun::new(input, settings)?)
}

pub fn replay_layers(path: &Path) -> Result<LayeredRun> {
    let exported: LayeredRun = serde_json::from_slice(&read_bounded(path, 256 * 1024 * 1024)?)?;
    Ok(exported.replay()?)
}

pub fn run_fire_sale(
    input: Option<&Path>,
    max_rounds: Option<u32>,
    price_fit: Option<&Path>,
) -> Result<beacon_core::fire_sale::Run> {
    use beacon_core::fire_sale::{Inputs, Run, Settings};

    let mut input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => Inputs::example()?,
    };
    if let Some(path) = price_fit {
        let fit: calibration::Report =
            serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?;
        fit.apply(&mut input)?;
    }
    let mut settings = Settings::default();
    if let Some(limit) = max_rounds {
        settings.max_rounds = limit;
    }
    Ok(Run::new(input, settings)?)
}

pub fn fit_price_impact(input: Option<&Path>) -> Result<calibration::Report> {
    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => calibration::Input::example()?,
    };
    Ok(calibration::Report::new(input)?)
}

pub fn replay_price_fit(path: &Path) -> Result<calibration::Report> {
    let fit: calibration::Report = serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?;
    Ok(fit.replay()?)
}

pub fn replay_fire_sale(path: &Path) -> Result<beacon_core::fire_sale::Run> {
    let exported: beacon_core::fire_sale::Run =
        serde_json::from_slice(&read_bounded(path, 256 * 1024 * 1024)?)?;
    Ok(exported.replay()?)
}

pub fn run_funding_spiral(
    input: Option<&Path>,
    max_iterations: Option<u32>,
) -> Result<beacon_core::funding::Run> {
    use beacon_core::funding::{Inputs, Run, Settings};

    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => Inputs::example()?,
    };
    let mut settings = Settings::default();
    if let Some(limit) = max_iterations {
        settings.max_iterations = limit;
    }
    Ok(Run::new(input, settings)?)
}

pub fn replay_funding_spiral(path: &Path) -> Result<beacon_core::funding::Run> {
    let exported: beacon_core::funding::Run =
        serde_json::from_slice(&read_bounded(path, 256 * 1024 * 1024)?)?;
    Ok(exported.replay()?)
}

pub fn run_balance_sheet(
    input: Option<&Path>,
    max_iterations: Option<u32>,
) -> Result<beacon_core::regulatory::Run> {
    use beacon_core::regulatory::{Inputs, Run};

    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => Inputs::example()?,
    };
    let mut settings = Settings::default();
    if let Some(limit) = max_iterations {
        settings.max_iterations = limit;
    }
    Ok(Run::new(input, settings)?)
}

pub fn replay_balance_sheet(path: &Path) -> Result<beacon_core::regulatory::Run> {
    let exported: beacon_core::regulatory::Run =
        serde_json::from_slice(&read_bounded(path, 256 * 1024 * 1024)?)?;
    Ok(exported.replay()?)
}

pub fn estimate_network(
    input: Option<&Path>,
    settings: beacon_core::estimation::Settings,
) -> Result<beacon_core::estimation::Run> {
    use beacon_core::estimation::{Inputs, Run};

    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => Inputs::example()?,
    };
    Ok(Run::new(input, settings)?)
}

pub fn replay_estimate_network(path: &Path) -> Result<beacon_core::estimation::Run> {
    let exported: beacon_core::estimation::Run =
        serde_json::from_slice(&read_bounded(path, 256 * 1024 * 1024)?)?;
    Ok(exported.replay()?)
}

pub(crate) fn portfolio_case(path: Option<&Path>) -> Result<portfolio::Case> {
    match path {
        Some(path) => Ok(serde_json::from_slice(&read_bounded(
            path,
            portfolio::MAX_INPUT_BYTES,
        )?)?),
        None => Ok(portfolio::eba::sample()?),
    }
}

pub fn run_portfolio_overlap(path: Option<&Path>) -> Result<portfolio::Report> {
    Ok(portfolio::Report::run(portfolio_case(path)?)?)
}

pub fn replay_portfolio_overlap(path: &Path) -> Result<portfolio::Report> {
    let report: portfolio::Report =
        serde_json::from_slice(&read_bounded(path, portfolio::MAX_REPORT_BYTES)?)?;
    Ok(report.replay()?)
}

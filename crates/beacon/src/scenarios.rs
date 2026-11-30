use std::path::Path;

use anyhow::Result;
use beacon_core::layered::{LayeredInput, LayeredRun, Settings};

use crate::store::read_bounded;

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

#[cfg(target_os = "macos")]
pub fn save_result(run: &impl serde::Serialize, destination: &Path) -> Result<()> {
    use anyhow::Context;
    use std::io::Write;

    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut staged, run)?;
    staged.write_all(b"\n")?;
    staged.as_file().sync_all()?;
    staged
        .persist_noclobber(destination)
        .with_context(|| format!("Save a new result at {}", destination.display()))?;
    Ok(())
}

pub fn run_fire_sale(
    input: Option<&Path>,
    max_rounds: Option<u32>,
) -> Result<beacon_core::fire_sale::Run> {
    use beacon_core::fire_sale::{Inputs, Run, Settings};

    let input = match input {
        Some(path) => serde_json::from_slice(&read_bounded(path, 16 * 1024 * 1024)?)?,
        None => Inputs::example()?,
    };
    let mut settings = Settings::default();
    if let Some(limit) = max_rounds {
        settings.max_rounds = limit;
    }
    Ok(Run::new(input, settings)?)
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

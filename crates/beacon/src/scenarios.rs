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
pub fn save_layers(run: &LayeredRun, destination: &Path) -> Result<()> {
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

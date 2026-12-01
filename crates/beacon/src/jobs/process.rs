use std::io::{self, BufWriter, Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use beacon_core::queue::{Output, Request};

const MAX_INPUT: usize = 32 * 1024 * 1024;
const MAX_OUTPUT: u64 = 256 * 1024 * 1024;

pub(super) fn calculate(
    request: Request,
    mut checkpoint: impl FnMut() -> beacon_core::Result<()>,
) -> Result<Output> {
    checkpoint()?;
    let input = serde_json::to_vec(&request)?;
    ensure!(
        input.len() <= MAX_INPUT,
        "The saved scenario inputs exceed the job size limit."
    );
    let mut process = Process(
        Command::new(std::env::current_exe()?)
            .args(["job", "scenario-worker"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("Start the scenario worker.")?,
    );
    let mut lease = process
        .0
        .stdin
        .take()
        .context("Open the scenario worker input.")?;
    let mut output = process
        .0
        .stdout
        .take()
        .context("Open the scenario worker result.")?
        .take(MAX_OUTPUT + 1);
    let mut errors = process
        .0
        .stderr
        .take()
        .context("Open the scenario worker status.")?
        .take(4096);
    let result_reader = thread::spawn(move || {
        let mut body = Vec::new();
        output.read_to_end(&mut body)?;
        Ok::<_, io::Error>(body)
    });
    let error_reader = thread::spawn(move || {
        let mut text = Vec::new();
        errors.read_to_end(&mut text)?;
        Ok::<_, io::Error>(String::from_utf8_lossy(&text).trim().to_owned())
    });
    let outcome = (|| {
        lease.write_all(&(input.len() as u64).to_le_bytes())?;
        lease.write_all(&input)?;
        loop {
            checkpoint()?;
            if let Some(status) = process.0.try_wait()? {
                return Ok::<_, anyhow::Error>(status);
            }
            thread::sleep(Duration::from_millis(50));
        }
    })();
    drop(lease);
    drop(process);
    let result = result_reader
        .join()
        .map_err(|_| anyhow::anyhow!("The scenario result reader stopped."))??;
    let error = error_reader
        .join()
        .map_err(|_| anyhow::anyhow!("The scenario status reader stopped."))??;
    let status = outcome?;
    ensure!(
        result.len() as u64 <= MAX_OUTPUT,
        "The scenario result is too large to save."
    );
    ensure!(
        status.success(),
        "{}",
        if error.is_empty() {
            "The scenario worker stopped without a result."
        } else {
            &error
        }
    );
    serde_json::from_slice(&result).context("Read the saved scenario result.")
}

struct Process(Child);

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(crate) fn serve() -> Result<()> {
    let request = {
        let mut input = io::stdin().lock();
        let mut header = [0; 8];
        input.read_exact(&mut header)?;
        let size = usize::try_from(u64::from_le_bytes(header))?;
        ensure!(
            (1..=MAX_INPUT).contains(&size),
            "Invalid scenario job size."
        );
        let mut bytes = vec![0; size];
        input.read_exact(&mut bytes)?;
        serde_json::from_slice::<Request>(&bytes)?
    };
    ensure!(
        matches!(request, Request::Scenario(_)),
        "The scenario worker needs a scenario job."
    );
    // The pipe stays open while the parent owns the workspace worker lock.
    // EOF also stops this process when the parent is forcibly closed.
    thread::spawn(|| {
        let _ = io::stdin().read(&mut [0]);
        std::process::exit(1);
    });
    let report = request.calculate()?;
    let mut output = BufWriter::new(io::stdout().lock());
    serde_json::to_writer(&mut output, &report)?;
    output.flush()?;
    Ok(())
}

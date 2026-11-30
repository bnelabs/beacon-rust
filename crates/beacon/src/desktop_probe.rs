use std::cell::RefCell;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, ensure};
use eframe::egui::{Context as EguiContext, ViewportCommand};
use serde::Serialize;

const IDLE: Duration = Duration::from_secs(2);

#[derive(Serialize)]
pub(crate) struct Metrics {
    first_usable_frame_ms: f64,
    settled_idle_rss_bytes: u64,
    settle_ms: u128,
    architecture: &'static str,
}

pub(crate) type Measurement = Rc<RefCell<Option<Result<Metrics>>>>;

pub(crate) struct Probe {
    started: Instant,
    ready: Option<Instant>,
    result: Measurement,
}

impl Probe {
    pub(crate) fn new(result: Measurement) -> Self {
        Self {
            started: Instant::now(),
            ready: None,
            result,
        }
    }

    pub(crate) fn update(&mut self, ctx: &EguiContext, ready: bool, error: Option<&str>) {
        if self.result.borrow().is_some() {
            return;
        }
        if let Some(error) = error {
            *self.result.borrow_mut() = Some(Err(anyhow::anyhow!("{error}")));
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        if !ready {
            return;
        }
        let ready_at = *self.ready.get_or_insert_with(Instant::now);
        let settling = IDLE.saturating_sub(ready_at.elapsed());
        if !settling.is_zero() {
            ctx.request_repaint_after(settling);
            return;
        }
        let metrics = resident_bytes().map(|settled_idle_rss_bytes| Metrics {
            first_usable_frame_ms: ready_at.duration_since(self.started).as_secs_f64() * 1000.0,
            settled_idle_rss_bytes,
            settle_ms: IDLE.as_millis(),
            architecture: std::env::consts::ARCH,
        });
        *self.result.borrow_mut() = Some(metrics);
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}

fn resident_bytes() -> Result<u64> {
    let output = Command::new("/bin/ps")
        .args(["-o", "rss=", "-p"])
        .arg(std::process::id().to_string())
        .output()
        .context("Read the desktop process's resident memory")?;
    ensure!(
        output.status.success(),
        "The process memory measurement failed."
    );
    let kib: u64 = std::str::from_utf8(&output.stdout)?.trim().parse()?;
    kib.checked_mul(1024)
        .context("Resident memory exceeds the measurement range.")
}

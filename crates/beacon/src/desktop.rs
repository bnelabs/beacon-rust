use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use beacon_core::legacy::ImportedSnapshot;
use beacon_core::legacy::exposure::ImportedExposure;
use beacon_core::legacy::jobs::ArchivedJob;
use beacon_core::monitoring::{Feed, View};
use beacon_core::queue::{Entry, Replayed, Request, State};
use beacon_core::{Assumptions, Clock, Run, parse_cutoff, study};
use chrono::{DateTime, SecondsFormat, Utc};
use eframe::egui::{self, Color32, FontId, RichText, TextStyle};

use crate::desktop_assistant::{self, Action as AssistantAction};
use crate::desktop_bea::{self, Action as BeaAction};
use crate::desktop_failures::{self, Action as FailureAction};
use crate::desktop_filings::{self, Action as FilingAction};
use crate::desktop_jobs::{self, Action as JobAction};
use crate::desktop_liquidity;
use crate::desktop_models::{self, Action as ModelsAction};
use crate::desktop_monitor::{self, Action};
use crate::desktop_network::{self, NetworkView};
use crate::desktop_news::{self, Action as NewsAction};
use crate::desktop_probe::{Measurement, Metrics, Probe};
use crate::desktop_scenarios::{self, Action as ScenarioAction};
use crate::desktop_storage::{self, Action as StorageAction};
use crate::store::ArchivedJobSummary;
use crate::store::Store;
use crate::workflow::{Preview, Selection, parse_endowment, preview};
use crate::{backup, export, filings, jobs, legacy, monitoring, news, scenarios};

pub(crate) const INK: Color32 = Color32::from_rgb(24, 39, 51);
pub(crate) const MUTED: Color32 = Color32::from_rgb(78, 96, 108);
const PAPER: Color32 = Color32::from_rgb(249, 249, 246);
const SIDEBAR: Color32 = Color32::from_rgb(239, 243, 241);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(29, 96, 89);
pub(crate) const ALERT: Color32 = Color32::from_rgb(150, 53, 35);

pub fn launch(db: PathBuf) -> Result<()> {
    run_window(db, None)
}

pub(crate) fn profile() -> Result<Metrics> {
    let temporary = tempfile::tempdir()?;
    let measurement = Measurement::default();
    let probe = Probe::new(measurement.clone());
    run_window(temporary.path().join("beacon.redb"), Some(probe))?;
    measurement
        .borrow_mut()
        .take()
        .context("The desktop closed before the measurement completed.")?
}

fn run_window(db: PathBuf, probe: Option<Probe>) -> Result<()> {
    let mark =
        eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/beacon-mark.png"))?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1150.0, 800.0])
            .with_min_inner_size([800.0, 590.0])
            .with_icon(mark.clone()),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "BEACON",
        options,
        Box::new(move |context| {
            let ctx = &context.egui_ctx;
            style(ctx);
            ctx.enable_accesskit();
            let logo = ctx.load_texture(
                "BEACON mark",
                egui::ColorImage::from_rgba_unmultiplied(
                    [mark.width as usize, mark.height as usize],
                    &mark.rgba,
                ),
                egui::TextureOptions::LINEAR,
            );
            let mut app = Desktop::new(db, logo);
            app.probe = probe;
            app.open_workspace(ctx, app.db.clone(), false);
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow::anyhow!("{error}"))
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum Page {
    Guide,
    Clearing,
    Monitoring,
    Liquidity,
    Scenarios,
    Models,
    Jobs,
    Workspace,
    Connections,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
enum MonitorTab {
    Rates,
    Alerts,
    News,
    Filings,
    BankFailures,
    Bea,
    Custom,
}

struct Desktop {
    logo: egui::TextureHandle,
    page: Page,
    monitor: desktop_monitor::Panel,
    monitor_tab: MonitorTab,
    refresh_worker: Option<RefreshWorker>,
    refresh_retry: Option<Instant>,
    monitor_poll_at: Instant,
    monitor_modified: Option<SystemTime>,
    news: desktop_news::Panel,
    filings: desktop_filings::Panel,
    failures: desktop_failures::Panel,
    bea: desktop_bea::Panel,
    custom_sources: crate::desktop_sources::Panel,
    scenarios: desktop_scenarios::Panel,
    models: desktop_models::Panel,
    liquidity: desktop_liquidity::Panel,
    network_map: desktop_network::Panel,
    legacy_catalogue: Vec<legacy::Summary>,
    legacy_snapshot: Option<Box<ImportedSnapshot>>,
    legacy_cutoff: String,
    legacy_exposures: desktop_storage::Exposures,
    archived_jobs: desktop_jobs::Panel,
    assistant: desktop_assistant::Panel,
    queue_worker: Option<QueueWorker>,
    db: PathBuf,
    catalogue: Vec<(String, String)>,
    selected: Option<Selection>,
    cutoff: String,
    inspected: Option<Box<Preview>>,
    run: Option<Box<Run>>,
    edit_endowment: bool,
    bank: String,
    amount: String,
    job: Option<Receiver<Result<Update>>>,
    status: Option<(bool, String)>,
    probe: Option<Probe>,
}

enum Update {
    Opened {
        path: PathBuf,
        catalogue: Vec<(String, String)>,
        monitoring: Vec<View>,
        news: beacon_core::news::View,
        filings: Box<beacon_core::filings::View>,
        bea: beacon_core::bea::Archive,
        legacy: Vec<legacy::Summary>,
        exposure_sources: Vec<String>,
        archived_jobs: Vec<ArchivedJobSummary>,
        queue: Vec<Entry>,
    },
    Monitoring(Vec<View>),
    News {
        view: beacon_core::news::View,
        added: Option<usize>,
    },
    Filings {
        view: Box<beacon_core::filings::View>,
        imported: Option<usize>,
    },
    Bea(beacon_core::bea::Archive, usize),
    BankFailures(Box<beacon_core::failures::View>, Option<bool>),
    CustomSources(Vec<beacon_core::custom_source::Source>),
    CustomPreview(Box<beacon_core::custom_source::Checked>),
    CustomView(
        Arc<beacon_core::custom_source::View>,
        Option<usize>,
        Option<String>,
    ),
    Scenario(desktop_scenarios::Report),
    Notice(String),
    Imported {
        catalogue: Vec<(String, String)>,
        selected: Selection,
        cutoff: String,
        inspection: Box<Preview>,
        message: String,
    },
    Inspected(Box<Preview>),
    Cleared(Box<Run>),
    Exported(PathBuf),
    LegacyImported {
        snapshot: Box<ImportedSnapshot>,
        catalogue: Vec<legacy::Summary>,
        inserted: bool,
    },
    LegacyOpened(Box<ImportedSnapshot>),
    LegacyExposureImported {
        archived: Box<ImportedExposure>,
        sources: Vec<String>,
        inserted: bool,
    },
    LegacyExposureOpened(Option<Box<ImportedExposure>>),
    ArchivedJobImported {
        archive: Box<ArchivedJob>,
        catalogue: Vec<ArchivedJobSummary>,
        inserted: bool,
    },
    ArchivedJobOpened(Box<ArchivedJob>),
    Queued(Entry),
    QueueEntry(Entry),
    QueueRefreshed(Vec<Entry>),
    QueuedResult(u64, Replayed),
    AssistantModels(Vec<crate::assistant::AvailableModel>),
    AssistantResult(Box<crate::assistant::Report>),
    SavedModel(Box<beacon_core::calibration::Report>),
    ForecastStudy(Arc<beacon_core::outlook::Report>),
    MonthlySources(Vec<beacon_core::custom_source::Source>),
    MonthlyForecast(Arc<beacon_core::outlook::monthly::Report>),
    LiquidityCollection(Box<crate::liquidity::Collection>),
    LiquidityReport(Arc<beacon_core::liquidity::Report>),
    WeeklyFunding(Arc<beacon_core::liquidity::weekly::Report>),
    LiquidityExplanation(beacon_core::liquidity::Explanation),
    FundingShock(beacon_core::liquidity::shock::Report),
    CreditArchive(Arc<beacon_core::primary_credit::Archive>),
}

struct QueueWorker {
    stop: Arc<AtomicBool>,
    events: Receiver<QueueEvent>,
}

struct RefreshWorker {
    workspace: PathBuf,
    feed: Feed,
    result: Receiver<Result<()>>,
}

enum QueueEvent {
    Changed(Entry),
    Finished(Result<Vec<Entry>>),
}

impl Drop for QueueWorker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Desktop {
    fn new(db: PathBuf, logo: egui::TextureHandle) -> Self {
        Self {
            logo,
            page: Page::Guide,
            monitor: desktop_monitor::Panel::default(),
            monitor_tab: MonitorTab::Rates,
            custom_sources: crate::desktop_sources::Panel::default(),
            refresh_worker: None,
            refresh_retry: None,
            monitor_poll_at: Instant::now(),
            monitor_modified: None,
            news: desktop_news::Panel::default(),
            filings: desktop_filings::Panel::default(),
            failures: desktop_failures::Panel::default(),
            bea: desktop_bea::Panel::default(),
            scenarios: desktop_scenarios::Panel::default(),
            models: desktop_models::Panel::default(),
            liquidity: desktop_liquidity::Panel::default(),
            network_map: desktop_network::Panel::default(),
            legacy_catalogue: Vec::new(),
            legacy_snapshot: None,
            legacy_cutoff: today(),
            legacy_exposures: desktop_storage::Exposures::default(),
            archived_jobs: desktop_jobs::Panel::default(),
            assistant: desktop_assistant::Panel::default(),
            queue_worker: None,
            db,
            catalogue: Vec::new(),
            selected: None,
            cutoff: today(),
            inspected: None,
            run: None,
            edit_endowment: false,
            bank: String::new(),
            amount: "0".to_owned(),
            job: None,
            status: None,
            probe: None,
        }
    }

    fn work(
        &mut self,
        ctx: &egui::Context,
        caption: &str,
        operation: impl FnOnce() -> Result<Update> + Send + 'static,
    ) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        self.status = Some((false, caption.to_owned()));
        self.job = Some(receiver);
        std::thread::spawn(move || {
            let _ = sender.send(operation());
            ctx.request_repaint();
        });
    }

    fn open_workspace(&mut self, ctx: &egui::Context, path: PathBuf, existing: bool) {
        self.work(ctx, "Opening local workspace…", move || {
            let catalogue = if existing {
                Store::open_existing(&path)?.catalogue()?
            } else {
                Store::open(&path)?.catalogue()?
            };
            let monitoring = monitoring::views(&path, &Feed::ALL, Utc::now())?;
            let legacy = legacy::list(&path)?;
            let (exposure_sources, archived_jobs, news, filings, bea) = {
                let store = Store::open(&path)?;
                (
                    store.legacy_exposure_sources()?,
                    store.archived_jobs()?,
                    store.news()?.as_of(Utc::now()),
                    store.filings()?.as_of(None, Utc::now()),
                    store.bea()?,
                )
            };
            let queue = jobs::list(&path)?;
            Ok(Update::Opened {
                path,
                catalogue,
                monitoring,
                news,
                filings: Box::new(filings),
                bea,
                legacy,
                exposure_sources,
                archived_jobs,
                queue,
            })
        });
    }

    fn storage_action(&mut self, ctx: &egui::Context, action: StorageAction) {
        let (caption, verb) = match &action {
            StorageAction::Save(_) => ("Saving a workspace backup…", "Backup saved"),
            StorageAction::Verify(_) => ("Checking workspace backup…", "Backup verified"),
            StorageAction::Restore { .. } => {
                ("Restoring to a new workspace…", "Workspace restored")
            }
            StorageAction::Open(_) => ("Opening local workspace…", "Workspace opened"),
            StorageAction::ImportLegacy(_) => {
                ("Verifying legacy export…", "Legacy snapshot imported")
            }
            StorageAction::OpenLegacy(_) => ("Reading legacy snapshot…", "Legacy snapshot opened"),
            StorageAction::ImportExposures(_) => {
                ("Verifying legacy exposures…", "Legacy exposures imported")
            }
            StorageAction::FindExposures { .. } => {
                ("Reading exposure history…", "Exposure vintage opened")
            }
        };
        if let StorageAction::Open(path) = action {
            self.open_workspace(ctx, path, true);
            return;
        }
        let db = self.db.clone();
        self.work(ctx, caption, move || {
            let summary = match action {
                StorageAction::Save(destination) => backup::create(&db, &destination)?,
                StorageAction::Verify(archive) => backup::verify(&archive)?,
                StorageAction::Restore {
                    archive,
                    destination,
                } => backup::restore(&archive, &destination)?,
                StorageAction::Open(_) => unreachable!("Handled workspace open"),
                StorageAction::ImportLegacy(path) => {
                    let summary = legacy::import(&db, &path)?;
                    let catalogue = legacy::list(&db)?;
                    let snapshot =
                        Store::open(&db)?.legacy_snapshot(&summary.snapshot.snapshot_id)?;
                    return Ok(Update::LegacyImported {
                        snapshot: Box::new(snapshot),
                        catalogue,
                        inserted: summary.inserted,
                    });
                }
                StorageAction::OpenLegacy(id) => {
                    return Ok(Update::LegacyOpened(Box::new(
                        Store::open(&db)?.legacy_snapshot(&id)?,
                    )));
                }
                StorageAction::ImportExposures(path) => {
                    let (archived, inserted) = legacy::import_exposure(&db, &path)?;
                    let sources = Store::open(&db)?.legacy_exposure_sources()?;
                    return Ok(Update::LegacyExposureImported {
                        archived: Box::new(archived),
                        sources,
                        inserted,
                    });
                }
                StorageAction::FindExposures { source, cutoff } => {
                    let archived = Store::open(&db)?.legacy_exposure_as_of(&source, cutoff)?;
                    return Ok(Update::LegacyExposureOpened(archived.map(Box::new)));
                }
            };
            Ok(Update::Notice(format!(
                "{verb} · Datasets {} · Monitoring histories {} · Legacy snapshots {} · Exposure vintages {} · Archived jobs {}",
                summary.datasets, summary.monitoring_histories, summary.legacy_snapshots, summary.legacy_exposures, summary.legacy_jobs
            )))
        });
    }

    fn job_action(&mut self, ctx: &egui::Context, action: JobAction) {
        let caption = match &action {
            JobAction::Work => {
                self.start_queue(ctx);
                return;
            }
            JobAction::Refresh => "Reading job history…",
            JobAction::Cancel(_) => "Canceling job…",
            JobAction::Retry(_) => "Queueing a new attempt…",
            JobAction::ViewResult(_) => "Replaying the saved result…",
            JobAction::ExportResult { .. } => "Saving the verified result…",
            JobAction::Import(_) => "Verifying legacy job and result files…",
            JobAction::Open(_) => "Reading archived job…",
            JobAction::SaveArtifact { .. } => "Saving a verified copy…",
        };
        let db = self.db.clone();
        self.work(ctx, caption, move || match action {
            JobAction::Work => unreachable!("Handled queue worker launch"),
            JobAction::Refresh => Ok(Update::QueueRefreshed(jobs::list(&db)?)),
            JobAction::Cancel(id) => {
                jobs::with_store(&db, |store| Ok(Update::QueueEntry(store.cancel_job(id)?)))
            }
            JobAction::Retry(id) => {
                jobs::with_store(&db, |store| Ok(Update::QueueEntry(store.retry_job(id)?)))
            }
            JobAction::ViewResult(id) => Ok(Update::QueuedResult(id, jobs::result(&db, id)?)),
            JobAction::ExportResult { id, destination } => {
                match jobs::result(&db, id)? {
                    Replayed::Clearing(run) => export::write(&run, &destination)?,
                    Replayed::Scenario { report, .. } => {
                        export::write_scenario_result(&report, &destination)?
                    }
                }
                Ok(Update::Exported(destination))
            }
            JobAction::Import(path) => {
                let imported = legacy::import_job(&db, &path)?;
                let store = Store::open(&db)?;
                Ok(Update::ArchivedJobImported {
                    archive: Box::new(store.archived_job(&imported.archive.archive_id)?),
                    catalogue: store.archived_jobs()?,
                    inserted: imported.inserted,
                })
            }
            JobAction::Open(id) => Ok(Update::ArchivedJobOpened(Box::new(
                Store::open(&db)?.archived_job(&id)?,
            ))),
            JobAction::SaveArtifact {
                archive_id,
                filename,
                destination,
            } => {
                let archive = Store::open(&db)?.archived_job(&archive_id)?;
                legacy::save_job_artifact(&archive, &filename, &destination)?;
                Ok(Update::Exported(destination))
            }
        });
    }

    fn start_queue(&mut self, ctx: &egui::Context) {
        if self.queue_worker.is_some() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = Arc::clone(&stop);
        let (sender, events) = mpsc::channel();
        let db = self.db.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = jobs::drain(&db, &worker_stop, |entry| {
                let _ = sender.send(QueueEvent::Changed(entry));
                ctx.request_repaint();
            });
            let _ = sender.send(QueueEvent::Finished(result));
            ctx.request_repaint();
        });
        self.status = None;
        self.queue_worker = Some(QueueWorker { stop, events });
    }

    fn assistant_action(&mut self, ctx: &egui::Context, action: AssistantAction) {
        let caption = match &action {
            AssistantAction::SaveKey { .. } => "Saving key in macOS Keychain…",
            AssistantAction::Models { .. } => "Checking available models…",
            AssistantAction::Run { .. } => "Working with the selected provider…",
        };
        self.work(ctx, caption, move || match action {
            AssistantAction::SaveKey { connection, key } => {
                connection.save_key(key.trim())?;
                Ok(Update::Notice(
                    "Provider key saved in macOS Keychain.".to_owned(),
                ))
            }
            AssistantAction::Models { connection, key } => {
                let key = if connection.public_catalogue() {
                    None
                } else {
                    key.or_else(|| connection.key_from_keychain())
                };
                Ok(Update::AssistantModels(connection.models(key.as_deref())?))
            }
            AssistantAction::Run {
                connection,
                key,
                model,
                task,
                tools,
            } => {
                let key = key.or_else(|| connection.key_from_keychain());
                Ok(Update::AssistantResult(Box::new(connection.run(
                    key.as_deref(),
                    &model,
                    &task,
                    &tools,
                )?)))
            }
        });
    }

    fn poll_queue(&mut self) {
        let Some(worker) = &self.queue_worker else {
            return;
        };
        loop {
            match worker.events.try_recv() {
                Ok(QueueEvent::Changed(entry)) => self.archived_jobs.merge(entry),
                Ok(QueueEvent::Finished(result)) => {
                    self.queue_worker = None;
                    match result {
                        Ok(entries) => entries
                            .into_iter()
                            .for_each(|entry| self.archived_jobs.merge(entry)),
                        Err(error) => self.status = Some((true, format!("{error:#}"))),
                    }
                    return;
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.queue_worker = None;
                    self.status = Some((true, "The queue worker stopped. Refresh job history to recover interrupted jobs.".to_owned()));
                    return;
                }
            }
        }
    }

    fn storage_workspace(&mut self, ui: &mut egui::Ui) {
        ui.heading("Local workspace");
        if let Some(name) = self.db.file_name() {
            ui.monospace(name.to_string_lossy());
        }
        ui.add_space(7.0);
        ui.label(format!("Imported datasets {}", self.catalogue.len()));
        ui.label("Save a backup to move your work or recover it later. A restore creates a new workspace file. Use Open workspace to switch to it.");
        ui.add_space(18.0);
        self.legacy_snapshot_workspace(ui);
        ui.add_space(18.0);
        if let Some(action) = self.legacy_exposures.show(ui) {
            self.storage_action(&ui.ctx().clone(), action);
        }
    }

    fn legacy_snapshot_workspace(&mut self, ui: &mut egui::Ui) {
        ui.label(RichText::new("Legacy archives").size(19.0).strong());
        if self.legacy_catalogue.is_empty() {
            ui.label("Import a BEACON 6.2.4 export manifest to inspect a captured snapshot.");
            return;
        }
        let previous = self
            .legacy_snapshot
            .as_ref()
            .map(|snapshot| snapshot.snapshot.snapshot_id.clone());
        let mut next = previous.clone();
        let current = self
            .legacy_snapshot
            .as_ref()
            .map(|snapshot| archive_label(&snapshot.snapshot.job_id, snapshot.captured_at))
            .unwrap_or_else(|| "Choose a legacy snapshot".to_owned());
        egui::ComboBox::from_id_salt("legacy-snapshot")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for row in &self.legacy_catalogue {
                    ui.selectable_value(
                        &mut next,
                        Some(row.snapshot_id.clone()),
                        archive_label(&row.job_id, row.captured_at),
                    );
                }
            });
        if next != previous
            && let Some(id) = next
        {
            self.storage_action(&ui.ctx().clone(), StorageAction::OpenLegacy(id));
        }
        if let Some(snapshot) = &self.legacy_snapshot {
            desktop_storage::legacy_view(ui, snapshot, &mut self.legacy_cutoff);
        }
    }

    fn monitor_action(&mut self, ctx: &egui::Context, action: Action) {
        let db = self.db.clone();
        let caption = match action {
            Action::Inspect(_) => "Reading the local data vintage…",
            Action::Refresh(_) => "Checking the selected data sources…",
            Action::ChangeThreshold(_, _) => "Updating the local threshold…",
            Action::ChangeSchedule(_, _) => "Updating automatic refresh…",
        };
        let cutoff = self.monitor.cutoff_text();
        self.work(ctx, caption, move || {
            let views = match action {
                Action::Inspect(cutoff) => {
                    let cutoff = monitor_cutoff(&cutoff)?;
                    monitoring::views(&db, &Feed::ALL, cutoff)?
                }
                Action::Refresh(Some(feed)) => {
                    monitoring::refresh(&db, &[feed])?;
                    monitoring::views(&db, &Feed::ALL, Utc::now())?
                }
                Action::Refresh(None) => monitoring::refresh(&db, &Feed::ALL)?,
                Action::ChangeThreshold(feed, rule) => {
                    let cutoff = monitor_cutoff(&cutoff)?;
                    monitoring::set_threshold(&db, feed, rule)?;
                    monitoring::views(&db, &Feed::ALL, cutoff)?
                }
                Action::ChangeSchedule(feed, interval) => {
                    let cutoff = monitor_cutoff(&cutoff)?;
                    monitoring::set_schedule(&db, feed, interval)?;
                    monitoring::views(&db, &Feed::ALL, cutoff)?
                }
            };
            Ok(Update::Monitoring(views))
        });
    }

    fn poll_scheduled_refresh(&mut self, ctx: &egui::Context) {
        if self.job.is_some() {
            return;
        }
        if let Some(worker) = &self.refresh_worker {
            let result = match worker.result.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err(anyhow::anyhow!(
                    "The scheduled refresh stopped before completion."
                )),
            };
            let same_workspace = worker.workspace == self.db;
            self.refresh_worker = None;
            if same_workspace {
                if let Err(error) = result {
                    self.status = Some((
                        true,
                        format!("Automatic refresh could not finish. {error:#}"),
                    ));
                    self.refresh_retry = Some(Instant::now() + Duration::from_secs(30));
                    ctx.request_repaint_after(Duration::from_secs(30));
                } else {
                    self.monitor_poll_at = Instant::now();
                    self.monitor_modified = None;
                }
            }
        }
        let now = Instant::now();
        if now >= self.monitor_poll_at {
            self.monitor_poll_at = now + Duration::from_secs(30);
            ctx.request_repaint_after(Duration::from_secs(30));
            // A CLI or assistant can change monitoring while this workspace is open.
            let modified = std::fs::metadata(&self.db)
                .and_then(|stat| stat.modified())
                .ok();
            if modified.is_some() && modified != self.monitor_modified {
                self.monitor_modified = modified;
                let db = self.db.clone();
                let cutoff = self.monitor.background_cutoff();
                self.work(ctx, "Reading updated monitoring records…", move || {
                    Ok(Update::Monitoring(monitoring::cached_views(
                        &db,
                        &Feed::ALL,
                        cutoff,
                    )?))
                });
                return;
            }
        }
        ctx.request_repaint_after(self.monitor_poll_at.saturating_duration_since(now));
        let Some((feed, due)) = self.monitor.next_refresh() else {
            return;
        };
        let wait_for_due = (due - Utc::now()).to_std().unwrap_or_default();
        let wait_for_retry = self.refresh_retry.map_or(Duration::ZERO, |retry| {
            retry.saturating_duration_since(Instant::now())
        });
        let wait = wait_for_due.max(wait_for_retry);
        if !wait.is_zero() {
            ctx.request_repaint_after(wait.min(Duration::from_secs(60)));
            return;
        }
        self.refresh_retry = None;
        let workspace = self.db.clone();
        let path = workspace.clone();
        let (sender, result) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(monitoring::refresh_if_due(&path, feed));
            ctx.request_repaint();
        });
        self.refresh_worker = Some(RefreshWorker {
            workspace,
            feed,
            result,
        });
    }

    fn news_action(&mut self, ctx: &egui::Context, action: NewsAction) {
        let path = self.db.clone();
        let caption = match action {
            NewsAction::Inspect(_) => "Reading saved releases…",
            NewsAction::Refresh => "Checking the Federal Reserve feed…",
        };
        self.work(ctx, caption, move || {
            let (view, added) = match action {
                NewsAction::Inspect(value) => (news::views(&path, monitor_cutoff(&value)?)?, None),
                NewsAction::Refresh => {
                    let refreshed = news::refresh(&path)?;
                    (refreshed.view, Some(refreshed.added))
                }
            };
            Ok(Update::News { view, added })
        });
    }

    fn filing_action(&mut self, ctx: &egui::Context, action: FilingAction) {
        let workspace = self.db.clone();
        match action {
            FilingAction::Inspect { company, cutoff } => {
                self.work(ctx, "Reading saved filings…", move || {
                    let company = if company.trim().is_empty() {
                        None
                    } else {
                        Some(company.parse()?)
                    };
                    let view = filings::status(&workspace, company, monitor_cutoff(&cutoff)?)?;
                    Ok(Update::Filings {
                        view: Box::new(view),
                        imported: None,
                    })
                });
            }
            FilingAction::Import { older } => {
                let Some(path) = rfd::FileDialog::new()
                    .add_filter("EDGAR JSON", &["json"])
                    .pick_file()
                else {
                    return;
                };
                self.work(ctx, "Checking the EDGAR file…", move || {
                    let result = filings::import(&workspace, &path, older, older.is_some())?;
                    Ok(Update::Filings {
                        view: Box::new(result.view),
                        imported: Some(result.imported.added_or_revised),
                    })
                });
            }
            FilingAction::Refresh { company, older } => {
                self.work(ctx, "Checking SEC EDGAR…", move || {
                    let result = filings::refresh(&workspace, company, older.as_deref())?;
                    Ok(Update::Filings {
                        view: Box::new(result.view),
                        imported: Some(result.imported.added_or_revised),
                    })
                });
            }
        }
    }

    fn bea_action(&mut self, ctx: &egui::Context, action: BeaAction) {
        let db = self.db.clone();
        let caption = match &action {
            BeaAction::Refresh => "Checking the official BEA workbook…",
            BeaAction::Import(_) => "Checking the BEA workbook…",
            BeaAction::Export(_, _, _) => "Saving the selected estimates…",
        };
        self.work(ctx, caption, move || match action {
            BeaAction::Refresh => {
                let (archive, added) = crate::bea_data::refresh(&db)?;
                Ok(Update::Bea(archive, added))
            }
            BeaAction::Import(path) => {
                let (archive, added) = crate::bea_data::import(&db, &path)?;
                Ok(Update::Bea(archive, added))
            }
            BeaAction::Export(view, path, csv) => {
                if csv {
                    export::write_bytes(view.csv()?.as_bytes(), &path)?;
                } else {
                    export::write_json(&view, &path)?;
                }
                Ok(Update::Exported(path))
            }
        });
    }

    fn custom_source_action(
        &mut self,
        ctx: &egui::Context,
        action: crate::desktop_sources::Action,
    ) {
        use crate::desktop_sources::Action;
        let db = self.db.clone();
        self.work(ctx, "Checking your data source…", move || {
            let update = match action {
                Action::List => Update::CustomSources(crate::custom_sources::list(&db)?),
                Action::Show(id, cutoff) => {
                    let at = if cutoff.trim().is_empty() {
                        Utc::now()
                    } else {
                        beacon_core::parse_cutoff(&cutoff)?
                    };
                    let view = crate::custom_sources::show(&db, &id, at)?;
                    Update::CustomView(Arc::new(view), None, None)
                }
                Action::Preview(source, file, auth) => Update::CustomPreview(Box::new(
                    crate::custom_sources::check(*source, file.as_deref(), auth)?,
                )),
                Action::Save(checked) => {
                    let (view, added) = crate::custom_sources::save(&db, *checked)?;
                    Update::CustomView(Arc::new(view), Some(added), None)
                }
                Action::Refresh(id, auth) => match crate::custom_sources::refresh(&db, &id, auth) {
                    Ok((view, added)) => Update::CustomView(Arc::new(view), Some(added), None),
                    Err(error) => {
                        let view = crate::custom_sources::show(&db, &id, Utc::now())?;
                        Update::CustomView(Arc::new(view), None, Some(error.to_string()))
                    }
                },
                Action::Export(view, path, csv) => {
                    if csv {
                        export::write_bytes(view.csv()?.as_bytes(), &path)?;
                    } else {
                        export::write_json(view.as_ref(), &path)?;
                    }
                    Update::Exported(path)
                }
            };
            Ok(update)
        });
    }

    fn bank_failure_action(&mut self, ctx: &egui::Context, action: FailureAction) {
        use crate::failure_data;
        let db = self.db.clone();
        let message = match &action {
            FailureAction::Read(_) => "Reading the saved FDIC edition…",
            FailureAction::Refresh => "Checking both FDIC sources…",
            FailureAction::Import(_, _) => "Checking the FDIC source files…",
            FailureAction::Export(_, _, _) => "Saving the selected closures…",
        };
        self.work(ctx, message, move || {
            let (view, changed) = match action {
                FailureAction::Read(cutoff) => {
                    (failure_data::status(&db, monitor_cutoff(&cutoff)?)?, None)
                }
                FailureAction::Refresh => {
                    let (view, changed) = failure_data::refresh(&db)?;
                    (view, Some(changed))
                }
                FailureAction::Import(closures, bankfind) => {
                    let (view, changed) = failure_data::import(&db, &closures, &bankfind)?;
                    (view, Some(changed))
                }
                FailureAction::Export(view, path, csv) => {
                    if csv {
                        export::write_bytes(&view.csv()?, &path)?;
                    } else {
                        export::write_json(view.as_ref(), &path)?;
                    }
                    return Ok(Update::Exported(path));
                }
            };
            Ok(Update::BankFailures(Box::new(view), changed))
        });
    }

    fn monitor_sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.selectable_value(
            &mut self.monitor_tab,
            MonitorTab::Rates,
            "Rates and indicators",
        );
        ui.selectable_value(&mut self.monitor_tab, MonitorTab::Alerts, "Alert history");
        ui.selectable_value(&mut self.monitor_tab, MonitorTab::News, "News and releases");
        ui.selectable_value(
            &mut self.monitor_tab,
            MonitorTab::Bea,
            "US output and income",
        );
        ui.selectable_value(
            &mut self.monitor_tab,
            MonitorTab::Filings,
            "Company filings",
        );
        if ui
            .selectable_value(
                &mut self.monitor_tab,
                MonitorTab::BankFailures,
                "U.S. bank failures",
            )
            .changed()
        {
            self.bank_failure_action(&ctx, self.failures.open());
        }
        if ui
            .selectable_value(
                &mut self.monitor_tab,
                MonitorTab::Custom,
                "Your data sources",
            )
            .changed()
        {
            self.custom_source_action(&ctx, crate::desktop_sources::Action::List);
        }
        if let Some(worker) = &self.refresh_worker
            && worker.workspace == self.db
        {
            ui.label(
                RichText::new(format!("Checking {}", worker.feed.contract().title))
                    .small()
                    .color(MUTED),
            );
        }
        ui.add_space(6.0);
        ui.separator();
        ui.add_space(4.0);
        match self.monitor_tab {
            MonitorTab::Rates | MonitorTab::Alerts => {
                if let Some(action) = self.monitor.sidebar(ui) {
                    self.monitor_action(&ctx, action);
                }
            }
            MonitorTab::News => {
                if let Some(action) = self.news.sidebar(ui) {
                    self.news_action(&ctx, action);
                }
            }
            MonitorTab::Filings => {
                if let Some(action) = self.filings.sidebar(ui) {
                    self.filing_action(&ctx, action);
                }
            }
            MonitorTab::BankFailures => {
                if let Some(action) = self.failures.sidebar(ui) {
                    self.bank_failure_action(&ctx, action);
                }
            }
            MonitorTab::Bea => {
                if let Some(action) = self.bea.sidebar(ui) {
                    self.bea_action(&ctx, action);
                }
            }
            MonitorTab::Custom => {}
        }
    }

    fn scenario_action(&mut self, ctx: &egui::Context, action: ScenarioAction) {
        match action {
            ScenarioAction::Run(kind, path) => {
                self.scenarios.run = None;
                self.work(ctx, "Running the declared scenario…", move || {
                    let report = match kind {
                        desktop_scenarios::Kind::Layered => desktop_scenarios::Report::Priority(
                            Box::new(scenarios::clear_layers(path.as_deref(), None)?),
                        ),
                        desktop_scenarios::Kind::FireSale => {
                            desktop_scenarios::Report::ForcedSales(Box::new(
                                scenarios::run_fire_sale(path.as_deref(), None, None)?,
                            ))
                        }
                        desktop_scenarios::Kind::Funding => desktop_scenarios::Report::Funding(
                            Box::new(scenarios::run_funding_spiral(path.as_deref(), None)?),
                        ),
                        desktop_scenarios::Kind::Regulatory => {
                            desktop_scenarios::Report::Regulatory(Box::new(
                                scenarios::run_balance_sheet(path.as_deref(), None)?,
                            ))
                        }
                        desktop_scenarios::Kind::Estimation => {
                            desktop_scenarios::Report::EstimatedLinks(Box::new(
                                scenarios::estimate_network(path.as_deref(), Default::default())?,
                            ))
                        }
                        desktop_scenarios::Kind::Calibration => {
                            desktop_scenarios::Report::PriceFit(Box::new(
                                scenarios::fit_price_impact(path.as_deref())?,
                            ))
                        }
                        desktop_scenarios::Kind::Portfolio => {
                            desktop_scenarios::Report::PortfolioOverlap(Box::new(
                                scenarios::run_portfolio_overlap(path.as_deref())?,
                            ))
                        }
                    };
                    Ok(Update::Scenario(report))
                });
            }
            ScenarioAction::RunCalibrated { input, fit } => {
                self.scenarios.run = None;
                self.work(
                    ctx,
                    "Checking the saved fit and running the scenario…",
                    move || {
                        let run = scenarios::run_fire_sale(Some(&input), None, Some(&fit))?;
                        Ok(Update::Scenario(desktop_scenarios::Report::ForcedSales(
                            Box::new(run),
                        )))
                    },
                );
            }
            ScenarioAction::OpenCase(path) => {
                self.work(ctx, "Running the saved scenario inputs…", move || {
                    Ok(Update::Scenario(scenarios::run_case(&path)?))
                });
            }
            ScenarioAction::QueueCase(path) => {
                let db = self.db.clone();
                self.work(ctx, "Saving the scenario inputs for a job…", move || {
                    Ok(Update::Queued(jobs::submit_scenario(
                        &db,
                        scenarios::read_case(&path)?,
                        None,
                    )?))
                });
            }
            ScenarioAction::Save { path, inputs } => {
                let Some(run) = self.scenarios.run.clone() else {
                    return;
                };
                self.work(ctx, "Writing replayable JSON…", move || {
                    if inputs {
                        export::write_json(&run.case()?, &path)?;
                    } else {
                        export::write_json(run.as_ref(), &path)?;
                    }
                    Ok(Update::Exported(path))
                });
            }
            ScenarioAction::RecheckPortfolio(case) => {
                self.work(ctx, "Checking the concentration threshold…", move || {
                    let run = beacon_core::portfolio::Report::run(*case)?;
                    Ok(Update::Scenario(
                        desktop_scenarios::Report::PortfolioOverlap(Box::new(run)),
                    ))
                });
            }
            ScenarioAction::SavePortfolioPairs(path) => {
                let Some(run) = self.scenarios.run.clone() else {
                    return;
                };
                self.work(ctx, "Writing the pair comparisons…", move || {
                    let desktop_scenarios::Report::PortfolioOverlap(report) = run.as_ref() else {
                        anyhow::bail!("Run a portfolio comparison before exporting.");
                    };
                    export::write_bytes(report.pairs_csv()?.as_bytes(), &path)?;
                    Ok(Update::Exported(path))
                });
            }
        }
    }

    fn model_action(&mut self, ctx: &egui::Context, action: ModelsAction) {
        match action {
            ModelsAction::Monthly(action) => {
                use crate::desktop_monthly::Action;
                let db = self.db.clone();
                match action {
                    Action::LoadSources => {
                        self.work(ctx, "Finding your saved feeds…", move || {
                            Ok(Update::MonthlySources(crate::custom_sources::list(&db)?))
                        })
                    }
                    Action::Reference(files) => self.work(
                        ctx,
                        "Reading original releases and fitting the forecast…",
                        move || {
                            Ok(Update::MonthlyForecast(Arc::new(
                                crate::monthly_workbench::reference(&files)?,
                            )))
                        },
                    ),
                    Action::Fit {
                        target,
                        signals,
                        months,
                    } => self.work(
                        ctx,
                        "Aligning the dates and fitting the forecast…",
                        move || {
                            let plan = beacon_core::outlook::monthly::Plan::from_months(
                                months.each_ref().map(String::as_str),
                            )?;
                            Ok(Update::MonthlyForecast(Arc::new(
                                crate::monthly_workbench::saved(&db, plan, target, &signals)?,
                            )))
                        },
                    ),
                    Action::Open(path) => {
                        self.work(ctx, "Replaying the monthly forecast…", move || {
                            Ok(Update::MonthlyForecast(Arc::new(
                                crate::monthly_workbench::replay(&path)?,
                            )))
                        })
                    }
                    Action::Save(report, path, inputs) => {
                        self.work(ctx, "Saving the monthly forecast…", move || {
                            if inputs {
                                export::write_json(&report.input, &path)?;
                            } else {
                                export::write_json(report.as_ref(), &path)?;
                            }
                            Ok(Update::Exported(path))
                        })
                    }
                }
            }
            ModelsAction::Forecast(action) => match action {
                crate::desktop_outlook::Action::Fit(files) => self.work(
                    ctx,
                    "Reading archived releases and fitting the study…",
                    move || {
                        Ok(Update::ForecastStudy(Arc::new(crate::outlook::fit(
                            &files,
                            |_, _| {},
                        )?)))
                    },
                ),
                crate::desktop_outlook::Action::Open(path) => {
                    self.work(ctx, "Replaying the forecast study…", move || {
                        Ok(Update::ForecastStudy(Arc::new(crate::outlook::replay(
                            &path,
                        )?)))
                    })
                }
                crate::desktop_outlook::Action::Save(report, path) => {
                    self.work(ctx, "Saving the forecast study…", move || {
                        export::write_json(report.as_ref(), &path)?;
                        Ok(Update::Exported(path))
                    })
                }
            },
            ModelsAction::Liquidity => self.page = Page::Liquidity,
            ModelsAction::RepoLiquidity => {
                self.liquidity.select_repo_comparison();
                self.page = Page::Liquidity;
            }
            ModelsAction::Fit => {
                self.scenarios.show_price_fitting();
                self.page = Page::Scenarios;
            }
            ModelsAction::OpenSaved(path) => {
                self.models.saved_fit = None;
                self.work(ctx, "Checking the saved price fit…", move || {
                    Ok(Update::SavedModel(Box::new(scenarios::replay_price_fit(
                        &path,
                    )?)))
                });
            }
            ModelsAction::BrowseHuggingFace => {
                self.assistant
                    .choose_provider(crate::assistant::Provider::HuggingFace);
                self.page = Page::Connections;
            }
        }
    }

    fn liquidity_action(&mut self, ctx: &egui::Context, action: desktop_liquidity::Action) {
        match action {
            desktop_liquidity::Action::Collect(selection, include_us_repo_balances) => {
                let previous =
                    if self.liquidity.pending.as_ref().is_some_and(|pending| {
                        pending.matches(&selection, include_us_repo_balances)
                    }) {
                        self.liquidity.pending.take()
                    } else {
                        None
                    };
                let progress = Arc::clone(&self.liquidity.progress);
                let repaint = ctx.clone();
                self.work(
                    ctx,
                    "Collecting official data and training liquidity models…",
                    move || {
                        let mut collection = match previous {
                            Some(collection) => collection,
                            None => Box::new(crate::liquidity::Collection::new(
                                selection,
                                include_us_repo_balances,
                            )?),
                        };
                        let mut show_progress = |done, total, label: &str| {
                            if let Ok(mut progress) = progress.lock() {
                                *progress = Some((done, total, label.to_owned()));
                            }
                            repaint.request_repaint();
                        };
                        collection.check(&mut show_progress);
                        let result = if collection.complete() {
                            collection
                                .train(false, &mut show_progress)
                                .map(|report| Update::LiquidityReport(Arc::new(report)))
                        } else {
                            Ok(Update::LiquidityCollection(collection))
                        };
                        if let Ok(mut progress) = progress.lock() {
                            *progress = None;
                        }
                        result
                    },
                );
            }
            desktop_liquidity::Action::TrainAvailable => {
                if let Some(collection) = &self.liquidity.pending {
                    let input = collection.input(true);
                    self.work(ctx, "Training on the available markets…", move || {
                        Ok(Update::LiquidityReport(Arc::new(
                            beacon_core::liquidity::Report::fit(input?)?,
                        )))
                    });
                }
            }
            desktop_liquidity::Action::Open(path) => {
                self.work(ctx, "Checking the saved funding report…", move || {
                    Ok(Update::LiquidityReport(Arc::new(crate::liquidity::replay(
                        &path,
                    )?)))
                })
            }
            desktop_liquidity::Action::Export(report, path) => {
                self.work(ctx, "Saving the funding report…", move || {
                    crate::export::write_json(&*report, &path)?;
                    Ok(Update::Exported(path))
                })
            }
            desktop_liquidity::Action::Explain(report, market, date) => self.work(
                ctx,
                "Finding the closest earlier funding sessions…",
                move || {
                    Ok(Update::LiquidityExplanation(
                        beacon_core::liquidity::explain(&report.input, market, date)?,
                    ))
                },
            ),
            desktop_liquidity::Action::TestShock(report, settings) => self.work(
                ctx,
                "Checking the funding model’s response…",
                move || {
                    Ok(Update::FundingShock(
                        beacon_core::liquidity::shock::evaluate(&report.input, settings)?,
                    ))
                },
            ),
            desktop_liquidity::Action::ExportShock(report, path) => {
                self.work(ctx, "Saving the shock check…", move || {
                    export::write_json(&*report, &path)?;
                    Ok(Update::Exported(path))
                });
            }
            desktop_liquidity::Action::CompareWeekly(funding, archive) => self.work(
                ctx,
                "Comparing four methods on the same weeks…",
                move || {
                    use beacon_core::liquidity::weekly::{Input, Report};
                    let input = Input {
                        funding: funding.input.clone(),
                        borrowing: (*archive).clone(),
                    };
                    Ok(Update::WeeklyFunding(Arc::new(Report::run(input)?)))
                },
            ),
            desktop_liquidity::Action::OpenWeekly(path) => {
                self.work(ctx, "Rebuilding the saved weekly report…", move || {
                    Ok(Update::WeeklyFunding(Arc::new(
                        crate::liquidity::replay_weekly(&path)?,
                    )))
                })
            }
            desktop_liquidity::Action::ExportWeekly(report, path) => {
                self.work(ctx, "Saving the weekly funding report…", move || {
                    crate::export::write_json(&*report, &path)?;
                    Ok(Update::Exported(path))
                })
            }
            desktop_liquidity::Action::SampleCredit(archive) => self.work(
                ctx,
                "Checking the archived March 2023 releases…",
                move || {
                    Ok(Update::CreditArchive(Arc::new(
                        crate::fed_borrowing::sample((*archive).clone())?,
                    )))
                },
            ),
            desktop_liquidity::Action::CollectCredit(archive, dates) => self.work(
                ctx,
                "Collecting the dated Federal Reserve releases…",
                move || {
                    let archive = crate::fed_borrowing::collect((*archive).clone(), &dates)?;
                    Ok(Update::CreditArchive(Arc::new(archive)))
                },
            ),
            desktop_liquidity::Action::ImportCredit(archive, files) => {
                self.work(ctx, "Checking the selected Fed releases…", move || {
                    let archive = crate::fed_borrowing::import((*archive).clone(), &files)?;
                    Ok(Update::CreditArchive(Arc::new(archive)))
                })
            }
            desktop_liquidity::Action::OpenCredit(path) => {
                self.work(ctx, "Verifying the saved Fed archive…", move || {
                    Ok(Update::CreditArchive(Arc::new(crate::fed_borrowing::open(
                        &path,
                    )?)))
                })
            }
            desktop_liquidity::Action::ExportCredit(archive, path) => {
                self.work(ctx, "Saving the Fed borrowing archive…", move || {
                    crate::export::write_json(&*archive, &path)?;
                    Ok(Update::Exported(path))
                })
            }
        }
    }

    fn inspect(&mut self, ctx: &egui::Context) {
        let Some(selected) = self.selected.clone() else {
            return;
        };
        let db = self.db.clone();
        let cutoff = self.cutoff.clone();
        self.run = None;
        self.inspected = None;
        self.work(
            ctx,
            "Checking what was available by this date…",
            move || {
                Ok(Update::Inspected(Box::new(preview(
                    &db, &selected, &cutoff,
                )?)))
            },
        );
    }

    fn import(&mut self, ctx: &egui::Context, manifest: PathBuf) {
        let db = self.db.clone();
        self.work(ctx, "Validating and importing CSVs…", move || {
            let (summary, catalogue) = {
                let store = Store::open(&db)?;
                (store.import(&manifest)?, store.catalogue()?)
            };
            let message = format!(
                "Checked and added {} observations and {} versions of the payment network. {} already saved.",
                summary.inserted_observations,
                summary.inserted_network_editions,
                summary.already_present,
            );
            let selected = Selection::Imported(summary.dataset_id);
            let cutoff = today();
            let inspection = Box::new(preview(&db, &selected, &cutoff)?);
            Ok(Update::Imported {
                catalogue,
                selected,
                cutoff,
                inspection,
                message,
            })
        });
    }

    fn clear(&mut self, ctx: &egui::Context, queue: bool) {
        let Some(preview) = &self.inspected else {
            return;
        };
        let inputs = preview.inputs.clone();
        let override_text = self
            .edit_endowment
            .then(|| format!("{}={}", self.bank, self.amount.trim()));
        let db = self.db.clone();
        let caption = if queue {
            "Saving these inputs for the job…"
        } else {
            self.run = None;
            "Calculating what each institution can pay…"
        };
        self.work(ctx, caption, move || {
            let assumptions = Assumptions {
                endowment_override: override_text.as_deref().map(parse_endowment).transpose()?,
            };
            if queue {
                let request = Request::new(inputs, assumptions)?;
                let entry = jobs::with_store(&db, |store| store.submit_job(&request, None))?;
                Ok(Update::Queued(entry))
            } else {
                Ok(Update::Cleared(Box::new(Run::new(inputs, assumptions)?)))
            }
        });
    }

    fn export(&mut self, ctx: &egui::Context, report: bool) {
        let Some(run) = &self.run else { return };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a name for a new results folder")
            .set_file_name(if report {
                "BEACON Clearing Report"
            } else {
                "BEACON Result"
            })
            .save_file()
        else {
            return;
        };
        let run = run.clone();
        let caption = if report {
            "Writing the report and replay files…"
        } else {
            "Writing JSON and CSV…"
        };
        self.work(ctx, caption, move || {
            if report {
                export::write_report(&run, &path)?;
            } else {
                export::write(&run, &path)?;
            }
            Ok(Update::Exported(path))
        });
    }

    fn reset_override(&mut self) {
        self.edit_endowment = false;
        self.bank.clear();
        self.amount = "0".to_owned();
    }

    fn open_study(&mut self, ctx: &egui::Context) {
        self.reset_override();
        self.page = Page::Clearing;
        self.selected = Some(Selection::PublicStudy);
        self.cutoff = study::KNOWN_BY.to_owned();
        self.inspect(ctx);
    }

    fn pick_dataset(&mut self, ctx: &egui::Context) {
        if let Some(manifest) = rfd::FileDialog::new()
            .set_title("Open manifest.json next to the two CSV files")
            .add_filter("Dataset settings (JSON)", &["json"])
            .pick_file()
        {
            self.page = Page::Clearing;
            self.import(ctx, manifest);
        }
    }

    fn save_starter_files(&mut self, ctx: &egui::Context) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a new folder for the starter files")
            .set_file_name("BEACON Starter Data")
            .save_file()
        {
            self.work(ctx, "Saving the starter files…", move || {
                export::write_starter_files(&path)?;
                Ok(Update::Notice(format!(
                    "Starter files saved in {}. Open manifest.json to try an import.",
                    path.display()
                )))
            });
        }
    }

    fn save_study_files(&mut self, ctx: &egui::Context) {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Choose a new folder for the study files")
            .set_file_name("BEACON March 2023 Study")
            .save_file()
        else {
            return;
        };
        self.work(ctx, "Saving the study files…", move || {
            export::write_study_files(&path)?;
            Ok(Update::Notice(
                "Study files saved with the original BIS rows and import settings.".to_owned(),
            ))
        });
    }

    fn guide(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.add_space(6.0);
        ui.heading("See how financial stress spreads");
        ui.label(
            RichText::new("Check what was known on a date, see who can pay, and save the result so someone else can reproduce it.")
                .size(16.0)
                .color(MUTED),
        );
        ui.add_space(20.0);
        panel(Color32::WHITE).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new("March 2023 cross-border banking study").size(23.0).strong());
            ui.label("Start with 90 publicly reported claims between ten banking systems. Compare a fully funded baseline with a funding freeze in France.");
            ui.label(RichText::new("Source: Bank for International Settlements · Runs offline").small().color(MUTED));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.add(primary_button("Open March 2023 study")).clicked() {
                    self.open_study(&ctx);
                }
                if ui.button("Save study files…").clicked() {
                    self.save_study_files(&ctx);
                }
            });
        });
        ui.add_space(15.0);
        egui::CollapsingHeader::new("Start with your own data").show(ui, |ui| {
            ui.label("A dataset folder holds two CSVs and a settings file (manifest.json). Start from the example files to see the required columns, units, and who owes whom.");
            ui.horizontal_wrapped(|ui| {
                if ui.button("Save CSV starter files…").clicked() {
                    self.save_starter_files(&ctx);
                }
                if ui.button("Import CSV dataset…").clicked() {
                    self.pick_dataset(&ctx);
                }
            });
        });
        ui.add_space(17.0);
        ui.separator();
        ui.add_space(10.0);
        ui.label(
            RichText::new("What would you like to do?")
                .size(19.0)
                .strong(),
        );
        ui.add_space(4.0);
        for row in [
            [
                (
                    Page::Monitoring,
                    "Follow rates and releases",
                    "Check when a source published a number and when BEACON received it.",
                ),
                (
                    Page::Scenarios,
                    "Try a stress scenario",
                    "Test what happens if banks sell assets or lose access to funding.",
                ),
            ],
            [
                (
                    Page::Workspace,
                    "Back up or restore data",
                    "Keep a copy of your data or open an export from BEACON 6.2.4.",
                ),
                (
                    Page::Connections,
                    "Connect an assistant",
                    "Let a model you choose run BEACON calculations with the data you choose.",
                ),
            ],
        ] {
            ui.columns(2, |columns| {
                for (ui, (page, task, detail)) in columns.iter_mut().zip(row) {
                    if ui.button(task).clicked() {
                        self.page = page;
                    }
                    ui.label(RichText::new(detail).color(MUTED));
                }
            });
            ui.add_space(12.0);
        }
        egui::CollapsingHeader::new("About BEACON").show(ui, |ui| {
            ui.label(format!("BEACON Rust {}", env!("CARGO_PKG_VERSION")));
            ui.label("Work in progress. Expect occasional bugs and incomplete workflows during the migration.");
            ui.hyperlink_to(
                "Changelog and version policy",
                "https://github.com/bnelabs/beacon-rust/blob/main/CHANGELOG.md",
            );
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut chosen = self.selected.clone();
        let selected_name = match &chosen {
            Some(Selection::Imported(id)) => self
                .catalogue
                .iter()
                .find(|(candidate, _)| candidate == id)
                .map_or(id.as_str(), |(_, title)| title.as_str()),
            Some(Selection::Example) => "Solver test data",
            Some(Selection::PublicStudy) => "March 2023 banking study",
            None => "Choose a dataset",
        }
        .to_owned();

        ui.label(RichText::new("Choose data").size(18.0).strong());
        ui.add_space(9.0);
        ui.label("Dataset");
        egui::ComboBox::from_id_salt("dataset")
            .width(ui.available_width() - 8.0)
            .selected_text(selected_name)
            .show_ui(ui, |ui| {
                ui.selectable_value(
                    &mut chosen,
                    Some(Selection::PublicStudy),
                    "March 2023 banking study",
                );
                for (id, title) in &self.catalogue {
                    ui.selectable_value(&mut chosen, Some(Selection::Imported(id.clone())), title);
                }
            });

        if ui.button("Import CSV dataset…").clicked() {
            self.pick_dataset(&ctx);
            return;
        }

        if chosen != self.selected {
            if chosen == Some(Selection::PublicStudy) {
                self.open_study(&ctx);
            } else {
                self.cutoff = today();
                self.selected = chosen;
                self.reset_override();
                self.inspect(&ctx);
            }
        }

        if self.selected.is_none() {
            return;
        }
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(9.0);
        let label = ui.label(RichText::new("What was known by").strong());
        let cutoff = ui
            .add(
                egui::TextEdit::singleline(&mut self.cutoff)
                    .font(TextStyle::Monospace)
                    .desired_width(f32::INFINITY)
                    .hint_text("YYYY-MM-DD"),
            )
            .labelled_by(label.id);
        if cutoff.changed() {
            self.inspected = None;
            self.run = None;
            self.status = None;
        }
        ui.label(
            RichText::new("A date includes the whole day in UTC. You can also enter an exact time with its offset.")
                .small()
                .color(MUTED),
        );
        let enter = cutoff.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui.button("Show available data").clicked() || enter {
            self.inspect(&ctx);
        }
        if self.selected == Some(Selection::PublicStudy) && ui.button("Use study cutoff").clicked()
        {
            self.open_study(&ctx);
        }
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(inspection) = &self.inspected else {
            ui.heading("See what each bank can pay");
            if self.selected.is_some() {
                ui.label("Choose a date and select Show available data to check which records can be used.");
            } else {
                ui.label("Clearing estimates who can pay what they owe when each bank depends on payments from others.");
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add(primary_button("Open March 2023 study")).clicked() {
                        self.open_study(&ctx);
                    }
                    if ui.button("See the guide").clicked() {
                        self.page = Page::Guide;
                    }
                });
            }
            return;
        };
        let input = &inspection.inputs;
        let network = &input.manifest.network;
        let public_study = self.selected == Some(Selection::PublicStudy);
        ui.heading(&input.manifest.title);
        let date = if self.cutoff.parse::<chrono::NaiveDate>().is_ok() {
            input.as_of.format("%d %b %Y, end of day UTC")
        } else {
            input.as_of.format("%d %b %Y, %H:%M:%S UTC")
        };
        ui.label(
            RichText::new(format!(
                "Known by {date} · {}",
                if public_study {
                    "Reported claims · Assumed outside cash".to_owned()
                } else {
                    input.manifest.data_kind.to_string()
                }
            ))
            .color(MUTED),
        )
        .on_hover_text(utc(input.as_of));
        if public_study {
            ui.label("All 90 claims are treated as payable at once. The funding freeze removes France’s assumed outside cash while keeping the reported claims fixed.");
            egui::CollapsingHeader::new("Study source and assumptions").show(ui, |ui| {
                ui.label("March 31, 2023 · Ten banking systems · 90 of 90 possible cross-border links in this group.");
                ui.label("The claim follows the party ultimately responsible for repayment. The baseline assumes each system can cover any net payment due and has a further 2% of gross payments as a cash buffer.");
                ui.label("The results are modeled unpaid balances. Published claims cover several maturities and currencies. The study uses US dollar equivalents and leaves out other economies and domestic claims.");
                ui.hyperlink_to("Read the study method and download the source rows", "https://github.com/bnelabs/beacon-rust/tree/main/examples/bis-march-2023");
            });
        }
        ui.add_space(12.0);

        let mut clear = false;
        let mut queue = false;
        let mut export = false;
        let mut report = false;
        let mut study_case = None;
        if let Some(edition) = &input.network {
            panel(Color32::WHITE).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(RichText::new("Payment calculation").size(19.0).strong());
                let group = if public_study { "banking systems" } else { "institutions" };
                ui.label(RichText::new(format!(
                    "{} {group} · {} · data version {}",
                    network.institutions.len(), network.unit, edition.data.revision
                )).color(MUTED));
                ui.horizontal_wrapped(|ui| {
                    if public_study {
                        if ui.add(primary_button("Run baseline")).clicked() {
                            study_case = Some(false);
                        }
                        if ui.button("Run France funding freeze").clicked() {
                            study_case = Some(true);
                        }
                        if self.edit_endowment {
                            clear = ui.button("Run custom settings").clicked();
                        }
                    } else if self.run.is_some() {
                        report = ui.add(primary_button("Save report…")).clicked();
                        export = ui.button("Export JSON and CSV…").clicked();
                        clear = ui.button("Run clearing").clicked();
                    } else {
                        clear = ui.add(primary_button("Run clearing")).clicked();
                    }
                });
                if let Some(run) = &self.run {
                    if public_study {
                        ui.label(RichText::new(match &run.assumptions.endowment_override {
                            None => "Baseline",
                            Some(change) if change.institution == study::SHOCKED_SYSTEM && change.amount == 0.0 => "France funding freeze",
                            Some(_) => "Custom settings",
                        }).strong());
                        ui.horizontal_wrapped(|ui| {
                            report = ui.button("Save report…").clicked();
                            export = ui.button("Export JSON and CSV…").clicked();
                        });
                    }
                    result_view(ui, run);
                    ui.label(RichText::new("The report includes a PDF, a spreadsheet, and files that can replay this calculation.")
                        .small()
                        .color(MUTED));
                }
                ui.add_space(5.0);
                egui::CollapsingHeader::new("Calculation options").show(ui, |ui| {
                    let mut changed = ui.checkbox(
                        &mut self.edit_endowment,
                        "Change one institution’s starting funds",
                    ).changed();
                    if self.edit_endowment {
                        if self.bank.is_empty() {
                            self.bank = network.institutions[0].clone();
                        }
                        ui.horizontal_wrapped(|ui| {
                            let before = self.bank.clone();
                            egui::ComboBox::from_id_salt("bank")
                                .selected_text(&self.bank)
                                .show_ui(ui, |ui| {
                                    for id in &network.institutions {
                                        ui.selectable_value(&mut self.bank, id.clone(), id);
                                    }
                                });
                            changed |= self.bank != before;
                            let amount = ui.label(format!("Starting funds ({})", network.unit));
                            changed |= ui
                                .add(egui::TextEdit::singleline(&mut self.amount).desired_width(85.0))
                                .labelled_by(amount.id)
                                .changed();
                        });
                    }
                    if changed {
                        self.run = None;
                    }
                    ui.label(RichText::new("Save the exact inputs for a later run in Jobs.").small().color(MUTED));
                    queue = ui.button("Queue run").clicked();
                });
            });

            ui.add_space(10.0);
            egui::CollapsingHeader::new("Network data and receipts").show(ui, |ui| {
                let receipt = &edition.receipt;
                let edition = &edition.data;
                ui.label(format!(
                    "{} / {} · {} · revision {} · {}",
                    network.provider,
                    network.network_key,
                    edition.period,
                    edition.revision,
                    network.unit
                ));
                ui.label(
                    RichText::new(format!(
                        "Published {} · first seen {}",
                        published(edition.published_at),
                        utc(receipt.first_seen_at)
                    ))
                    .color(MUTED),
                );
                ui.label(format!("{} · {}", network.source, network.terms));
                egui::ScrollArea::both()
                    .id_salt("network-inputs")
                    .max_height(210.0)
                    .show_rows(
                        ui,
                        19.0,
                        edition.endowments.len() + edition.liabilities.len() + 2,
                        |ui, range| {
                            egui::Grid::new("network-records")
                                .striped(true)
                                .show(ui, |ui| {
                                    for index in range {
                                        if index == 0 {
                                            table_head(
                                                ui,
                                                &["Institution", "", "Starting funds (endowment)"],
                                            );
                                        } else if index <= edition.endowments.len() {
                                            let row = &edition.endowments[index - 1];
                                            ui.label(&row.institution);
                                            ui.label("");
                                            ui.monospace(row.amount.to_string());
                                            ui.end_row();
                                        } else if index == edition.endowments.len() + 1 {
                                            table_head(
                                                ui,
                                                &["Owes (debtor)", "Is owed (creditor)", "Amount"],
                                            );
                                        } else {
                                            let row = &edition.liabilities
                                                [index - edition.endowments.len() - 2];
                                            ui.label(&row.debtor);
                                            ui.label(&row.creditor);
                                            ui.monospace(row.amount.to_string());
                                            ui.end_row();
                                        }
                                    }
                                });
                        },
                    );
            });
            self.network_map.show(
                ui,
                "certified-exposure-map",
                NetworkView {
                    scope: &input.manifest.dataset_id,
                    revision: &inspection.certificate.input_digest,
                    as_of: input.as_of,
                    unit: network.unit,
                    links: &edition.data.liabilities,
                    example: (self.selected == Some(Selection::Example))
                        .then_some(desktop_network::Example::ThreeBank),
                },
            );
        } else {
            ui.colored_label(ALERT, "No payment network was available by this date.");
            ui.label("Try a later date or choose another dataset.");
        }

        egui::CollapsingHeader::new(format!(
            "Published observations ({})",
            input.observations.len()
        ))
        .id_salt("clearing-published-observations")
        .show(ui, |ui| {
            if input.observations.is_empty() {
                ui.label("No observations were available by this date.");
                return;
            }
            egui::ScrollArea::both()
                .id_salt("obs-scroll")
                .max_height(235.0)
                .show_rows(ui, 19.0, input.observations.len() + 1, |ui, range| {
                    egui::Grid::new("observations")
                        .striped(true)
                        .spacing([17.0, ui.spacing().item_spacing.y])
                        .show(ui, |ui| {
                            for index in range {
                                if index == 0 {
                                    table_head(
                                        ui,
                                        &[
                                            "Provider / series",
                                            "Period",
                                            "Rev.",
                                            "Value",
                                            "Published (UTC)",
                                            "First seen (UTC)",
                                        ],
                                    );
                                    continue;
                                }
                                let obs = &input.observations[index - 1];
                                let row = &obs.data;
                                ui.label(format!("{} / {}", row.provider, row.series_key));
                                ui.monospace(row.period.to_string());
                                ui.monospace(row.revision.to_string());
                                ui.label(row.value.map_or_else(
                                    || "Unavailable".into(),
                                    |value| format!("{value} {}", row.unit),
                                ));
                                ui.monospace(published(row.published_at));
                                ui.monospace(utc(obs.receipt.first_seen_at));
                                ui.end_row();
                            }
                        });
                });
        });
        egui::CollapsingHeader::new("Verification details").show(ui, |ui| {
            ui.label(format!("Policy {}", inspection.certificate.policy_version));
            ui.label(format!("Exact cutoff {}", utc(input.as_of)));
            ui.label(format!(
                "{} reported observations · {} recorded without a value",
                input.observations.len(),
                inspection.missing_observations()
            ));
            if let Some(time) = inspection.certificate.certified_at {
                ui.label(format!("Records last checked at {}", utc(time)));
            }
            ui.label("Input checksum (SHA-256)");
            ui.monospace(&inspection.certificate.input_digest);
            if input
                .network
                .as_ref()
                .is_some_and(|row| row.receipt.clock == Clock::Simulated)
            {
                ui.label("The example simulates when BEACON received and checked the records.");
            }
        });
        if let Some(freeze) = study_case {
            self.reset_override();
            if freeze {
                self.edit_endowment = true;
                self.bank = study::SHOCKED_SYSTEM.to_owned();
            }
            self.clear(&ctx, false);
        } else if clear || queue {
            self.clear(&ctx, queue);
        } else if export || report {
            self.export(&ctx, report);
        }
    }
}

impl eframe::App for Desktop {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_queue();
        let Some(job) = &self.job else {
            self.poll_scheduled_refresh(ctx);
            return;
        };
        let update = match job.try_recv() {
            Ok(update) => update,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => {
                Err(anyhow::anyhow!("The operation stopped before completion."))
            }
        };
        self.job = None;
        self.status = None;
        match update {
            Ok(Update::Opened {
                path,
                catalogue,
                monitoring,
                news,
                filings,
                bea,
                legacy,
                exposure_sources,
                archived_jobs,
                queue,
            }) => {
                self.queue_worker = None;
                self.db = path;
                self.refresh_retry = None;
                self.monitor_poll_at = Instant::now();
                self.monitor_modified = None;
                self.catalogue = catalogue;
                self.monitor = desktop_monitor::Panel::default();
                self.custom_sources = crate::desktop_sources::Panel::default();
                self.models.monthly = crate::desktop_monthly::Panel::default();
                if matches!(
                    self.monitor_tab,
                    MonitorTab::Custom | MonitorTab::BankFailures
                ) {
                    self.monitor_tab = MonitorTab::Rates;
                }
                self.monitor.update(monitoring);
                self.news = desktop_news::Panel::default();
                self.news.update(news, true);
                self.filings = desktop_filings::Panel::default();
                self.filings.update(*filings, true);
                self.failures = desktop_failures::Panel::default();
                self.bea = desktop_bea::Panel::default();
                self.bea.update(bea);
                self.selected = None;
                self.cutoff = today();
                self.inspected = None;
                self.run = None;
                self.network_map = desktop_network::Panel::default();
                self.legacy_catalogue = legacy;
                self.legacy_snapshot = None;
                self.legacy_cutoff = today();
                self.legacy_exposures = desktop_storage::Exposures::new(exposure_sources);
                self.archived_jobs = desktop_jobs::Panel {
                    catalogue: archived_jobs,
                    queue,
                    ..Default::default()
                };
                self.assistant.workspace_changed();
                self.models.saved_fit = None;
                self.reset_override();
            }
            Ok(Update::Monitoring(views)) => self.monitor.update(views),
            Ok(Update::BankFailures(view, changed)) => {
                self.failures.update(*view, changed.is_some());
                if let Some(changed) = changed {
                    let message = if changed {
                        "Saved a checked FDIC edition."
                    } else {
                        "The FDIC records match the saved edition."
                    };
                    self.status = Some((false, message.to_owned()));
                }
            }
            Ok(Update::Bea(archive, added)) => {
                self.bea.update(archive);
                self.status = Some((
                    false,
                    match added {
                        0 => "Workbook checked. Every estimate was already saved.".into(),
                        1 => "One estimate added to the workspace.".into(),
                        count => format!("{count} estimates added to the workspace."),
                    },
                ));
            }
            Ok(Update::News { view, added }) => {
                self.news.update(view, added.is_some());
                if let Some(count) = added {
                    let message = match count {
                        0 => "The Federal Reserve feed has no new or updated headlines.".to_owned(),
                        1 => "Saved one new or updated headline.".to_owned(),
                        _ => format!("Saved {count} new or updated headlines."),
                    };
                    self.status = Some((false, message));
                }
            }
            Ok(Update::Filings { view, imported }) => {
                self.filings.update(*view, imported.is_some());
                if let Some(count) = imported {
                    let message = match count {
                        0 => "The checked file has no new or updated filings.".to_owned(),
                        1 => "Saved one new or updated filing.".to_owned(),
                        _ => format!("Saved {count} new or updated filings."),
                    };
                    self.status = Some((false, message));
                }
            }
            Ok(Update::Scenario(run)) => self.scenarios.show_run(run),
            Ok(Update::Notice(message)) => self.status = Some((false, message)),
            Ok(Update::Imported {
                catalogue,
                selected,
                cutoff,
                inspection,
                message,
            }) => {
                self.catalogue = catalogue;
                self.selected = Some(selected);
                self.cutoff = cutoff;
                self.inspected = Some(inspection);
                self.run = None;
                self.reset_override();
                self.status = Some((false, message));
            }
            Ok(Update::Inspected(inspection)) => self.inspected = Some(inspection),
            Ok(Update::Cleared(run)) => self.run = Some(run),
            Ok(Update::Exported(path)) => {
                self.status = Some((false, format!("Exported {}", path.display())))
            }
            Ok(Update::LegacyImported {
                snapshot,
                catalogue,
                inserted,
            }) => {
                self.legacy_catalogue = catalogue;
                self.legacy_snapshot = Some(snapshot);
                self.legacy_cutoff = today();
                self.status = Some((
                    false,
                    if inserted {
                        "Legacy snapshot imported"
                    } else {
                        "Legacy snapshot already imported"
                    }
                    .to_owned(),
                ));
            }
            Ok(Update::LegacyOpened(snapshot)) => {
                self.legacy_snapshot = Some(snapshot);
                self.legacy_cutoff = today();
            }
            Ok(Update::LegacyExposureImported {
                archived,
                sources,
                inserted,
            }) => {
                self.legacy_exposures.imported(sources, archived);
                self.status = Some((
                    false,
                    if inserted {
                        "Legacy exposures imported"
                    } else {
                        "Exposure vintage already imported"
                    }
                    .to_owned(),
                ));
            }
            Ok(Update::LegacyExposureOpened(archived)) => {
                self.legacy_exposures.show_result(archived)
            }
            Ok(Update::ArchivedJobImported {
                archive,
                catalogue,
                inserted,
            }) => {
                self.archived_jobs.catalogue = catalogue;
                self.archived_jobs.selected = Some(archive);
                let message = if inserted {
                    "Legacy job imported"
                } else {
                    "Legacy job already imported"
                };
                self.status = Some((false, message.to_owned()));
            }
            Ok(Update::ArchivedJobOpened(archive)) => self.archived_jobs.selected = Some(archive),
            Ok(Update::Queued(entry)) => {
                self.archived_jobs.merge(entry);
                self.page = Page::Jobs;
            }
            Ok(Update::QueueEntry(entry)) => self.archived_jobs.merge(entry),
            Ok(Update::QueueRefreshed(entries)) => entries
                .into_iter()
                .for_each(|entry| self.archived_jobs.merge(entry)),
            Ok(Update::QueuedResult(id, result)) => match result {
                Replayed::Clearing(run) => self.archived_jobs.result = Some((id, run)),
                Replayed::Scenario { report, .. } => {
                    self.scenarios.show_run(report);
                    self.page = Page::Scenarios;
                    self.status = Some((false, format!("Scenario job #{id} replayed.")));
                }
            },
            Ok(Update::AssistantModels(models)) => {
                let message = match models.len() {
                    0 => "The provider returned an empty model list. You can enter a model name."
                        .to_owned(),
                    1 => "One model available.".to_owned(),
                    count => format!("{count} models available."),
                };
                self.status = Some((false, message));
                self.assistant.models = models;
            }
            Ok(Update::AssistantResult(report)) => self.assistant.result = Some(report),
            Ok(Update::LiquidityCollection(collection)) => {
                self.liquidity.pending = Some(collection);
                self.status = Some((
                    false,
                    "Some sources need another check. Completed batches are ready to reuse."
                        .to_owned(),
                ));
            }
            Ok(Update::LiquidityReport(report)) => {
                let partial = report.input.requested_coverage.is_some();
                self.liquidity.show_report(report);
                let message = if partial {
                    "Funding report checked for the available markets."
                } else {
                    "Funding report checked."
                };
                self.status = Some((false, message.to_owned()));
            }
            Ok(Update::WeeklyFunding(report)) => {
                self.status = Some((
                    false,
                    format!(
                        "Compared four methods across {} scored weeks.",
                        report.weeks.len()
                    ),
                ));
                self.liquidity.show_weekly(report);
            }
            Ok(Update::LiquidityExplanation(explanation)) => {
                self.liquidity.show_explanation(explanation);
            }
            Ok(Update::FundingShock(report)) => {
                self.liquidity.show_shock(report);
                self.status = Some((
                    false,
                    "Funding shock checked against the fitted model.".into(),
                ));
            }
            Ok(Update::CreditArchive(archive)) => {
                self.status = Some((
                    false,
                    format!("Checked {} Fed releases.", archive.releases.len()),
                ));
                self.liquidity.show_credit(archive);
            }
            Ok(Update::ForecastStudy(report)) => {
                self.models.forecast.report = Some(report);
                self.status = Some((false, "Forecast study is ready.".to_owned()));
            }
            Ok(Update::MonthlySources(sources)) => {
                self.models.monthly.sources = Some(sources);
                self.status = None;
            }
            Ok(Update::MonthlyForecast(report)) => {
                self.models.monthly.report = Some(report);
                self.status = Some((false, "Monthly forecast check is ready.".into()));
            }
            Ok(Update::CustomSources(sources)) => {
                self.custom_sources.sources(sources);
                self.status = None;
            }
            Ok(Update::CustomPreview(checked)) => {
                self.status = Some((
                    false,
                    "Preview ready. Review the dates and values, then save the source.".into(),
                ));
                self.custom_sources.preview = Some(checked);
            }
            Ok(Update::CustomView(view, added, problem)) => {
                self.custom_sources.saved(view);
                self.status = problem.map(|error| (true, error)).or_else(|| {
                    added
                        .map(|count| (false, format!("{count} new or revised observations saved.")))
                });
            }
            Ok(Update::SavedModel(report)) => {
                self.models.saved_fit = Some(report);
                self.status = Some((false, "Saved price fit verified.".to_owned()));
            }
            Err(error) => self.status = Some((true, format!("{error:#}"))),
        }
        self.poll_scheduled_refresh(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::top("header")
            .resizable(false)
            .frame(
                egui::Frame::new()
                    .fill(INK)
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.image((self.logo.id(), egui::vec2(30.0, 30.0)));
                    ui.label(
                        RichText::new("BEACON")
                            .size(22.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(10.0);
                    for (page, label) in [
                        (Page::Guide, "Guide"),
                        (Page::Clearing, "Clearing"),
                        (Page::Monitoring, "Monitoring"),
                        (Page::Liquidity, "Liquidity stress"),
                        (Page::Scenarios, "Scenarios"),
                        (Page::Models, "Models"),
                        (Page::Jobs, "Jobs"),
                        (Page::Workspace, "Workspace"),
                        (Page::Connections, "Connections"),
                    ] {
                        let selected = self.page == page;
                        let fill = if selected { ACCENT } else { INK };
                        if ui
                            .add(
                                egui::Button::selectable(
                                    selected,
                                    RichText::new(label).color(Color32::WHITE),
                                )
                                .fill(fill),
                            )
                            .clicked()
                            && self.page != page
                        {
                            self.page = page;
                            if self.job.is_none() {
                                self.status = None;
                            }
                        }
                    }
                });
            });
        if let Some((is_error, message)) = &self.status {
            egui::Panel::bottom("status")
                .resizable(false)
                .frame(
                    egui::Frame::new()
                        .fill(SIDEBAR)
                        .inner_margin(egui::Margin::symmetric(20, 9)),
                )
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if self.job.is_some() {
                            ui.add(egui::Spinner::new().size(14.0).color(ACCENT));
                        }
                        ui.label(RichText::new(message).color(if *is_error { ALERT } else { INK }));
                    });
                });
        }
        let active = self.job.is_none();
        if self.page != Page::Guide {
            egui::Panel::left("data")
                .resizable(false)
                .exact_size(262.0)
                .frame(
                    egui::Frame::new()
                        .fill(SIDEBAR)
                        .inner_margin(egui::Margin::same(18)),
                )
                .show(ui, |ui| {
                    ui.add_enabled_ui(active, |ui| match self.page {
                        Page::Guide => {}
                        Page::Clearing => self.sidebar(ui),
                        Page::Monitoring => self.monitor_sidebar(ui),
                        Page::Liquidity => {
                            if let Some(action) = self.liquidity.sidebar(ui) {
                                self.liquidity_action(&ui.ctx().clone(), action);
                            }
                        }
                        Page::Scenarios => {
                            if let Some(action) = self.scenarios.sidebar(ui) {
                                self.scenario_action(&ui.ctx().clone(), action);
                            }
                        }
                        Page::Models => {
                            if let Some(action) = self.models.sidebar(ui) {
                                self.model_action(&ui.ctx().clone(), action);
                            }
                        }
                        Page::Jobs => {
                            let queued = self
                                .archived_jobs
                                .queue
                                .iter()
                                .any(|entry| matches!(entry.state, State::Queued));
                            if let Some(action) =
                                desktop_jobs::sidebar(ui, self.queue_worker.is_some(), queued)
                            {
                                self.job_action(&ui.ctx().clone(), action);
                            }
                        }
                        Page::Workspace => {
                            if let Some(action) = desktop_storage::sidebar(ui) {
                                self.storage_action(&ui.ctx().clone(), action);
                            }
                        }
                        Page::Connections => {
                            if let Some(action) = self.assistant.sidebar(ui) {
                                self.assistant_action(&ui.ctx().clone(), action);
                            }
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(PAPER)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt((
                        self.page,
                        (self.page == Page::Monitoring).then_some(self.monitor_tab),
                    ))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_enabled_ui(active && self.job.is_none(), |ui| match self.page {
                            Page::Guide => {
                                ui.set_max_width(ui.available_width().min(850.0));
                                self.guide(ui);
                            }
                            Page::Clearing => self.workspace(ui),
                            Page::Scenarios => self.scenarios.workspace(ui),
                            Page::Liquidity => {
                                if let Some(action) = self.liquidity.workspace(ui) {
                                    self.liquidity_action(&ui.ctx().clone(), action);
                                }
                            }
                            Page::Models => {
                                if let Some(action) = self.models.workspace(ui) {
                                    self.model_action(&ui.ctx().clone(), action);
                                }
                            }
                            Page::Workspace => self.storage_workspace(ui),
                            Page::Connections => {
                                if let Some(action) = self.assistant.workspace(ui, &self.db) {
                                    self.assistant_action(&ui.ctx().clone(), action);
                                }
                            }
                            Page::Jobs => {
                                if let Some(action) = self.archived_jobs.workspace(ui) {
                                    self.job_action(&ui.ctx().clone(), action);
                                }
                            }
                            Page::Monitoring => match self.monitor_tab {
                                MonitorTab::Rates => {
                                    if let Some(action) = self.monitor.workspace(ui) {
                                        self.monitor_action(&ui.ctx().clone(), action);
                                    }
                                }
                                MonitorTab::Alerts => self.monitor.alert_history(ui),
                                MonitorTab::News => self.news.workspace(ui),
                                MonitorTab::Bea => {
                                    if let Some(action) = self.bea.workspace(ui) {
                                        self.bea_action(&ui.ctx().clone(), action);
                                    }
                                }
                                MonitorTab::Filings => {
                                    if let Some(action) = self.filings.workspace(ui) {
                                        self.filing_action(&ui.ctx().clone(), action);
                                    }
                                }
                                MonitorTab::BankFailures => {
                                    if let Some(action) = self.failures.workspace(ui) {
                                        self.bank_failure_action(&ui.ctx().clone(), action);
                                    }
                                }
                                MonitorTab::Custom => {
                                    if let Some(action) = self.custom_sources.show(ui) {
                                        self.custom_source_action(&ui.ctx().clone(), action);
                                    }
                                }
                            },
                        });
                    });
            });
        if let Some(probe) = &mut self.probe {
            let error = self
                .status
                .as_ref()
                .and_then(|(failed, message)| failed.then_some(message.as_str()));
            probe.update(ui.ctx(), self.job.is_none(), error);
        }
    }
}

pub(crate) fn result_view(ui: &mut egui::Ui, run: &Run) {
    let result = &run.result;
    let unit = run.inputs.manifest.network.unit;
    let study_result =
        run.inputs.manifest.dataset_id == study::ID && unit == beacon_core::Unit::Usd;
    let amount = |value: f64| {
        if study_result {
            format!("{:.2}", value / 1_000_000_000.0)
        } else {
            value.to_string()
        }
    };
    let display_unit = if study_result {
        "billion USD"
    } else {
        unit.as_str()
    };
    ui.add_space(13.0);
    ui.label(
        RichText::new(format!(
            "{} {display_unit} unpaid",
            amount(result.total_shortfall)
        ))
        .size(24.0)
        .strong()
        .color(INK),
    );
    let defaults = result
        .institutions
        .iter()
        .filter(|row| row.defaulted)
        .count();
    ui.label(
        RichText::new(format!(
            "{} of {} {display_unit} paid · {defaults} of {} {} could not pay in full",
            amount(result.total_paid),
            amount(result.total_nominal),
            result.institutions.len(),
            if study_result {
                "banking systems"
            } else {
                "institutions"
            },
        ))
        .color(MUTED),
    );
    if !result.converged {
        ui.colored_label(ALERT, "The calculation did not settle. Review the remaining error before using these amounts.");
    }
    if study_result {
        ui.label(
            RichText::new("Table amounts in billions of US dollars")
                .small()
                .color(MUTED),
        );
    }

    egui::ScrollArea::horizontal()
        .id_salt("result-scroll")
        .show(ui, |ui| {
            egui::Grid::new("payments")
                .striped(true)
                .spacing([19.0, 8.0])
                .show(ui, |ui| {
                    table_head(
                        ui,
                        &[
                            "Institution",
                            "Starting funds",
                            "Owes",
                            "Pays",
                            "Shortfall",
                            "Status",
                        ],
                    );
                    for row in &result.institutions {
                        ui.label(&row.institution);
                        ui.monospace(amount(row.endowment));
                        ui.monospace(amount(row.nominal));
                        ui.monospace(amount(row.paid));
                        ui.monospace(amount(row.shortfall));
                        if row.defaulted {
                            ui.colored_label(ALERT, "Unpaid balance").on_hover_text(
                                "This row did not pay the full amount due in the model.",
                            );
                        } else if row.nominal == 0.0 {
                            ui.label("No liabilities");
                        } else {
                            ui.colored_label(ACCENT, "Paid in full");
                        }
                        ui.end_row();
                    }
                });
        });
    egui::CollapsingHeader::new("Calculation details").show(ui, |ui| {
        let state = if result.converged {
            "Settled"
        } else {
            "Did not settle"
        };
        ui.label(format!(
            "{state} after {} rounds · largest remaining error {:.3e} {unit}",
            result.iterations, result.residual_max_abs,
        ));
        ui.label("Eisenberg–Noe clearing method");
        ui.label(&run.solver.version);
    });
}

pub(crate) fn primary_button(text: &'static str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(text).strong().color(Color32::WHITE)).fill(ACCENT)
}

pub(crate) fn panel(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(218, 226, 223)))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(15))
}

fn table_head(ui: &mut egui::Ui, entries: &[&str]) {
    for heading in entries {
        ui.label(RichText::new(*heading).small().strong().color(MUTED));
    }
    ui.end_row();
}

fn style(ctx: &egui::Context) {
    ctx.set_theme(egui::Theme::Light);
    ctx.global_style_mut(|style| {
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(14.0));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(28.0));
        style.visuals.override_text_color = Some(INK);
        style.visuals.selection.bg_fill = Color32::from_rgb(191, 225, 213);
        style.spacing.item_spacing = egui::vec2(8.0, 7.0);
        style.spacing.button_padding = egui::vec2(9.0, 5.0);
    });
}

fn today() -> String {
    Utc::now().date_naive().to_string()
}

fn archive_label(job_id: &str, captured_at: DateTime<Utc>) -> String {
    format!("{job_id} · {}", captured_at.date_naive())
}

fn monitor_cutoff(value: &str) -> Result<DateTime<Utc>> {
    if value.trim().is_empty() {
        Ok(Utc::now())
    } else {
        Ok(parse_cutoff(value)?)
    }
}

pub(crate) fn utc(time: DateTime<Utc>) -> String {
    time.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

fn published(time: Option<DateTime<Utc>>) -> String {
    time.map_or_else(|| "Unknown".to_owned(), utc)
}

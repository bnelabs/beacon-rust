use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use anyhow::{Context, Result};
use beacon_core::legacy::ImportedSnapshot;
use beacon_core::legacy::exposure::ImportedExposure;
use beacon_core::legacy::jobs::ArchivedJob;
use beacon_core::monitoring::{Feed, View};
use beacon_core::{Assumptions, Clock, EXAMPLE_AFTER, EXAMPLE_BEFORE, Run, parse_cutoff};
use chrono::{DateTime, SecondsFormat, Utc};
use eframe::egui::{self, Color32, FontId, RichText, TextStyle};

use crate::desktop_jobs::{self, Action as JobAction};
use crate::desktop_monitor::{self, Action};
use crate::desktop_network::{self, NetworkView};
use crate::desktop_probe::{Measurement, Metrics, Probe};
use crate::desktop_scenarios::{self, Action as ScenarioAction};
use crate::desktop_storage::{self, Action as StorageAction};
use crate::store::ArchivedJobSummary;
use crate::store::Store;
use crate::workflow::{Preview, Selection, parse_endowment, preview};
use crate::{backup, export, legacy, monitoring, scenarios};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Clearing,
    Monitoring,
    Scenarios,
    Jobs,
    Workspace,
}

struct Desktop {
    logo: egui::TextureHandle,
    page: Page,
    monitor: desktop_monitor::Panel,
    scenarios: desktop_scenarios::Panel,
    network_map: desktop_network::Panel,
    legacy_catalogue: Vec<legacy::Summary>,
    legacy_snapshot: Option<Box<ImportedSnapshot>>,
    legacy_cutoff: String,
    legacy_exposures: desktop_storage::Exposures,
    archived_jobs: desktop_jobs::Panel,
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
        legacy: Vec<legacy::Summary>,
        exposure_sources: Vec<String>,
        archived_jobs: Vec<ArchivedJobSummary>,
    },
    Monitoring(Vec<View>),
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
}

impl Desktop {
    fn new(db: PathBuf, logo: egui::TextureHandle) -> Self {
        Self {
            logo,
            page: Page::Clearing,
            monitor: desktop_monitor::Panel::default(),
            scenarios: desktop_scenarios::Panel::default(),
            network_map: desktop_network::Panel::default(),
            legacy_catalogue: Vec::new(),
            legacy_snapshot: None,
            legacy_cutoff: today(),
            legacy_exposures: desktop_storage::Exposures::default(),
            archived_jobs: desktop_jobs::Panel::default(),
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
            let store = Store::open(&path)?;
            let exposure_sources = store.legacy_exposure_sources()?;
            let archived_jobs = store.archived_jobs()?;
            Ok(Update::Opened {
                path,
                catalogue,
                monitoring,
                legacy,
                exposure_sources,
                archived_jobs,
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
            JobAction::Import(_) => "Verifying legacy job and result files…",
            JobAction::Open(_) => "Reading archived job…",
            JobAction::SaveArtifact { .. } => "Saving a verified copy…",
        };
        let db = self.db.clone();
        self.work(ctx, caption, move || match action {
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

    fn storage_workspace(&mut self, ui: &mut egui::Ui) {
        ui.heading("Local workspace");
        if let Some(name) = self.db.file_name() {
            ui.monospace(name.to_string_lossy());
        }
        ui.add_space(7.0);
        ui.label(format!("Imported datasets {}", self.catalogue.len()));
        ui.label(
            "A backup includes data vintages, provider history, thresholds and legacy imports.",
        );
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
            Action::SaveFredKey(_) => "Saving the key to macOS Keychain…",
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
                Action::SaveFredKey(key) => {
                    monitoring::save_fred_key(&key)?;
                    return Ok(Update::Notice(
                        "FRED key saved to macOS Keychain.".to_owned(),
                    ));
                }
            };
            Ok(Update::Monitoring(views))
        });
    }

    fn scenario_action(&mut self, ctx: &egui::Context, action: ScenarioAction) {
        match action {
            ScenarioAction::Run(kind, path) => {
                self.scenarios.run = None;
                self.work(ctx, "Running the declared scenario…", move || {
                    let report = match kind {
                        desktop_scenarios::Kind::Layered => desktop_scenarios::Report::Layered(
                            Box::new(scenarios::clear_layers(path.as_deref(), None)?),
                        ),
                        desktop_scenarios::Kind::FireSale => desktop_scenarios::Report::FireSale(
                            Box::new(scenarios::run_fire_sale(path.as_deref(), None)?),
                        ),
                        desktop_scenarios::Kind::Funding => desktop_scenarios::Report::Funding(
                            Box::new(scenarios::run_funding_spiral(path.as_deref(), None)?),
                        ),
                        desktop_scenarios::Kind::Regulatory => {
                            desktop_scenarios::Report::Regulatory(Box::new(
                                scenarios::run_balance_sheet(path.as_deref(), None)?,
                            ))
                        }
                        desktop_scenarios::Kind::Estimation => {
                            desktop_scenarios::Report::Estimation(Box::new(
                                scenarios::estimate_network(path.as_deref(), Default::default())?,
                            ))
                        }
                    };
                    Ok(Update::Scenario(report))
                });
            }
            ScenarioAction::Save(path) => {
                let Some(run) = self.scenarios.run.clone() else {
                    return;
                };
                self.work(ctx, "Writing replayable JSON…", move || {
                    export::write_json(run.as_ref(), &path)?;
                    Ok(Update::Exported(path))
                });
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
        self.work(ctx, "Certifying the selected vintage…", move || {
            Ok(Update::Inspected(Box::new(preview(
                &db, &selected, &cutoff,
            )?)))
        });
    }

    fn import(&mut self, ctx: &egui::Context, manifest: PathBuf) {
        let db = self.db.clone();
        self.work(ctx, "Validating and importing CSVs…", move || {
            let (summary, catalogue) = {
                let store = Store::open(&db)?;
                (store.import(&manifest)?, store.catalogue()?)
            };
            let message = format!(
                "Certified {} new observations and {} network editions. {} already present.",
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

    fn clear(&mut self, ctx: &egui::Context) {
        let Some(preview) = &self.inspected else {
            return;
        };
        let inputs = preview.inputs.clone();
        let override_text = self
            .edit_endowment
            .then(|| format!("{}={}", self.bank, self.amount.trim()));
        self.run = None;
        self.work(ctx, "Running Eisenberg–Noe clearing…", move || {
            let assumptions = Assumptions {
                endowment_override: override_text.as_deref().map(parse_endowment).transpose()?,
            };
            Ok(Update::Cleared(Box::new(Run::new(inputs, assumptions)?)))
        });
    }

    fn export(&mut self, ctx: &egui::Context) {
        let Some(run) = &self.run else { return };
        let Some(path) = rfd::FileDialog::new()
            .set_title("Create result folder")
            .set_file_name("BEACON Result")
            .save_file()
        else {
            return;
        };
        let run = run.clone();
        self.work(ctx, "Writing JSON and CSV…", move || {
            export::write(&run, &path)?;
            Ok(Update::Exported(path))
        });
    }

    fn reset_override(&mut self) {
        self.edit_endowment = false;
        self.bank.clear();
        self.amount = "0".to_owned();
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
            Some(Selection::Example) => "Three-bank example",
            None => "Choose a dataset",
        }
        .to_owned();

        ui.label(RichText::new("Data workspace").size(18.0).strong());
        ui.add_space(9.0);
        ui.label("Dataset");
        egui::ComboBox::from_id_salt("dataset")
            .width(ui.available_width() - 8.0)
            .selected_text(selected_name)
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, Some(Selection::Example), "Three-bank example");
                for (id, title) in &self.catalogue {
                    ui.selectable_value(&mut chosen, Some(Selection::Imported(id.clone())), title);
                }
            });

        if ui.button("Import CSV dataset…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open dataset manifest")
                .add_filter("JSON manifest", &["json"])
                .pick_file()
        {
            self.import(&ctx, path);
        }

        if ui.button("Open three-bank example").clicked() {
            chosen = Some(Selection::Example);
            self.cutoff = EXAMPLE_BEFORE.to_owned();
            self.selected = chosen.clone();
            self.reset_override();
            self.inspect(&ctx);
        }
        if chosen != self.selected {
            self.cutoff = if chosen == Some(Selection::Example) {
                EXAMPLE_BEFORE.to_owned()
            } else {
                today()
            };
            self.selected = chosen;
            self.reset_override();
            self.inspect(&ctx);
        }

        ui.add_space(16.0);
        ui.separator();
        ui.add_space(9.0);
        ui.label(RichText::new("As of (UTC)").strong());
        let cutoff = ui.add(
            egui::TextEdit::singleline(&mut self.cutoff)
                .font(TextStyle::Monospace)
                .desired_width(f32::INFINITY)
                .hint_text("YYYY-MM-DD"),
        );
        if cutoff.changed() {
            self.inspected = None;
            self.run = None;
            self.status = None;
        }
        ui.label(
            RichText::new("Date or timestamp with offset")
                .small()
                .color(MUTED),
        );
        let enter = cutoff.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if ui
            .add_enabled(
                self.selected.is_some(),
                egui::Button::new("Inspect vintage"),
            )
            .clicked()
            || (self.selected.is_some() && enter)
        {
            self.inspect(&ctx);
        }
        if self.selected == Some(Selection::Example) {
            ui.add_space(8.0);
            let before = ui.button("Before revision");
            let after = ui.button("After revision");
            if before.clicked() || after.clicked() {
                self.cutoff = if before.clicked() {
                    EXAMPLE_BEFORE
                } else {
                    EXAMPLE_AFTER
                }
                .to_owned();
                self.inspect(&ctx);
            }
        }
    }

    fn workspace(&mut self, ui: &mut egui::Ui) {
        let Some(inspection) = &self.inspected else {
            ui.heading(if self.selected.is_some() {
                "Inspect the selected dataset"
            } else {
                "Interbank clearing"
            });
            ui.label(if self.selected.is_some() {
                "Inspect a vintage to see the records available at its cutoff."
            } else {
                "Import a CSV dataset or open the synthetic three-bank example."
            });
            return;
        };
        let input = &inspection.inputs;
        ui.label(
            RichText::new(input.manifest.data_kind.to_string())
                .color(ACCENT)
                .strong(),
        );
        ui.heading(&input.manifest.title);
        ui.label(RichText::new(format!("As of {}", utc(input.as_of))).color(MUTED));
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Observations").size(19.0).strong());
        if input.observations.is_empty() {
            ui.label("No observations available at this cutoff.");
        } else {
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
        }

        ui.add_space(6.0);
        egui::CollapsingHeader::new("Certification details").show(ui, |ui| {
            ui.label(format!("Policy {}", inspection.certificate.policy_version));
            if let Some(time) = inspection.certificate.certified_at {
                ui.label(format!("Records last certified at {}", utc(time)));
            }
            ui.label("Input SHA-256");
            ui.monospace(&inspection.certificate.input_digest);
            if input
                .network
                .as_ref()
                .is_some_and(|row| row.receipt.clock == Clock::Simulated)
            {
                ui.label("The example uses simulated local receipt and certification times.");
            }
        });

        ui.add_space(14.0);
        ui.separator();
        ui.add_space(8.0);
        ui.label(RichText::new("Interbank clearing").size(19.0).strong());
        let Some(edition) = &input.network else {
            ui.label("No certified network was available at this cutoff.");
            return;
        };
        let network = &input.manifest.network;
        ui.label(format!(
            "{} / {} · {} · revision {} · {}",
            network.provider,
            network.network_key,
            edition.data.period,
            edition.data.revision,
            network.unit
        ));
        ui.label(
            RichText::new(format!(
                "Published {} · first seen {}",
                published(edition.data.published_at),
                utc(edition.receipt.first_seen_at),
            ))
            .color(MUTED),
        );
        egui::CollapsingHeader::new("Network inputs").show(ui, |ui| {
            let endowments = &edition.data.endowments;
            let liabilities = &edition.data.liabilities;
            ui.label(format!("{} · {}", network.source, network.terms));
            egui::ScrollArea::both()
                .id_salt("network-inputs")
                .max_height(210.0)
                .show_rows(
                    ui,
                    19.0,
                    endowments.len() + liabilities.len() + 2,
                    |ui, range| {
                        egui::Grid::new("network-records")
                            .striped(true)
                            .show(ui, |ui| {
                                for index in range {
                                    if index == 0 {
                                        table_head(ui, &["Institution", "", "Endowment"]);
                                    } else if index <= endowments.len() {
                                        let row = &endowments[index - 1];
                                        ui.label(&row.institution);
                                        ui.label("");
                                        ui.monospace(row.amount.to_string());
                                        ui.end_row();
                                    } else if index == endowments.len() + 1 {
                                        table_head(ui, &["Debtor", "Creditor", "Liability"]);
                                    } else {
                                        let row = &liabilities[index - endowments.len() - 2];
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
        let ids = &network.institutions;
        let mut changed = ui
            .checkbox(
                &mut self.edit_endowment,
                "Override one institution’s endowment",
            )
            .changed();
        if self.edit_endowment {
            if self.bank.is_empty() {
                self.bank = ids[0].clone();
            }
            ui.horizontal(|ui| {
                let before = self.bank.clone();
                egui::ComboBox::from_id_salt("bank")
                    .selected_text(&self.bank)
                    .show_ui(ui, |ui| {
                        for id in ids {
                            ui.selectable_value(&mut self.bank, id.clone(), id);
                        }
                    });
                changed |= self.bank != before;
                ui.label(format!("Endowment ({})", network.unit));
                changed |= ui
                    .add(egui::TextEdit::singleline(&mut self.amount).desired_width(85.0))
                    .changed();
            });
        }
        if changed {
            self.run = None;
        }
        ui.add_space(8.0);
        let mut clear = false;
        let mut export = false;
        ui.horizontal(|ui| {
            clear = ui.button("Run clearing").clicked();
            export = ui
                .add_enabled(
                    self.run.is_some(),
                    egui::Button::new("Export JSON and CSV…"),
                )
                .clicked();
        });
        let ctx = ui.ctx().clone();
        if clear {
            self.clear(&ctx);
        } else if export {
            self.export(&ctx);
        }
        if let Some(run) = &self.run {
            result_view(ui, run);
        }
    }
}

impl eframe::App for Desktop {
    fn logic(&mut self, _ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let Some(job) = &self.job else { return };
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
                legacy,
                exposure_sources,
                archived_jobs,
            }) => {
                self.db = path;
                self.catalogue = catalogue;
                self.monitor = desktop_monitor::Panel::default();
                self.monitor.update(monitoring);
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
                    selected: None,
                };
                self.reset_override();
            }
            Ok(Update::Monitoring(views)) => self.monitor.update(views),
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
                self.archived_jobs = desktop_jobs::Panel {
                    catalogue,
                    selected: Some(archive),
                };
                let message = if inserted {
                    "Legacy job imported"
                } else {
                    "Legacy job already imported"
                };
                self.status = Some((false, message.to_owned()));
            }
            Ok(Update::ArchivedJobOpened(archive)) => self.archived_jobs.selected = Some(archive),
            Err(error) => self.status = Some((true, format!("{error:#}"))),
        }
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
                ui.horizontal(|ui| {
                    ui.image((self.logo.id(), egui::vec2(30.0, 30.0)));
                    ui.label(
                        RichText::new("BEACON")
                            .size(22.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    ui.add_space(10.0);
                    for (page, label) in [
                        (Page::Clearing, "Clearing"),
                        (Page::Monitoring, "Monitoring"),
                        (Page::Scenarios, "Scenarios"),
                        (Page::Jobs, "Jobs"),
                        (Page::Workspace, "Workspace"),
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
                        {
                            self.page = page;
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
                            ui.spinner();
                        }
                        ui.label(RichText::new(message).color(if *is_error { ALERT } else { INK }));
                    });
                });
        }
        let active = self.job.is_none();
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
                    Page::Clearing => self.sidebar(ui),
                    Page::Monitoring => {
                        if let Some(action) = self.monitor.sidebar(ui) {
                            self.monitor_action(&ui.ctx().clone(), action);
                        }
                    }
                    Page::Scenarios => {
                        if let Some(action) = self.scenarios.sidebar(ui) {
                            self.scenario_action(&ui.ctx().clone(), action);
                        }
                    }
                    Page::Jobs => {
                        if let Some(action) = desktop_jobs::sidebar(ui) {
                            self.job_action(&ui.ctx().clone(), action);
                        }
                    }
                    Page::Workspace => {
                        if let Some(action) = desktop_storage::sidebar(ui) {
                            self.storage_action(&ui.ctx().clone(), action);
                        }
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(PAPER)
                    .inner_margin(egui::Margin::same(24)),
            )
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.add_enabled_ui(active && self.job.is_none(), |ui| match self.page {
                            Page::Clearing => self.workspace(ui),
                            Page::Scenarios => self.scenarios.workspace(ui),
                            Page::Workspace => self.storage_workspace(ui),
                            Page::Jobs => {
                                if let Some(action) = self.archived_jobs.workspace(ui) {
                                    self.job_action(&ui.ctx().clone(), action);
                                }
                            }
                            Page::Monitoring => {
                                if let Some(action) = self.monitor.workspace(ui) {
                                    self.monitor_action(&ui.ctx().clone(), action);
                                }
                            }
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

fn result_view(ui: &mut egui::Ui, run: &Run) {
    let result = &run.result;
    let unit = run.inputs.manifest.network.unit;
    ui.add_space(13.0);
    ui.label(
        RichText::new(format!(
            "Total shortfall {} {unit} · paid {} of {}",
            result.total_shortfall, result.total_paid, result.total_nominal
        ))
        .size(17.0)
        .strong(),
    );
    let (state, color) = if result.converged {
        ("Converged", ACCENT)
    } else {
        ("Did not converge", ALERT)
    };
    ui.label(
        RichText::new(format!(
            "{state} in {} iterations · max residual {:.3e} {unit}",
            result.iterations, result.residual_max_abs,
        ))
        .color(color),
    );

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
                            "Endowment",
                            "Owes",
                            "Pays",
                            "Shortfall",
                            "Status",
                        ],
                    );
                    for row in &result.institutions {
                        ui.label(&row.institution);
                        ui.monospace(row.endowment.to_string());
                        ui.monospace(row.nominal.to_string());
                        ui.monospace(row.paid.to_string());
                        ui.monospace(row.shortfall.to_string());
                        if row.defaulted {
                            ui.colored_label(ALERT, "Default");
                        } else if row.nominal == 0.0 {
                            ui.label("No liabilities");
                        } else {
                            ui.colored_label(ACCENT, "Paid in full");
                        }
                        ui.end_row();
                    }
                });
        });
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

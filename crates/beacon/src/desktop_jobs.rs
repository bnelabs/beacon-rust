use std::path::PathBuf;

use beacon_core::Run;
use beacon_core::legacy::jobs::{ArchivedJob, Status};
use beacon_core::queue::{Entry, State};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, result_view, utc};
use crate::desktop_scenarios::table;
use crate::store::ArchivedJobSummary;

#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) catalogue: Vec<ArchivedJobSummary>,
    pub(crate) selected: Option<Box<ArchivedJob>>,
    pub(crate) queue: Vec<Entry>,
    pub(crate) result: Option<(u64, Box<Run>)>,
}

pub(crate) enum Action {
    Work,
    Refresh,
    Cancel(u64),
    Retry(u64),
    ViewResult(u64),
    ExportResult {
        id: u64,
        destination: PathBuf,
    },
    Import(PathBuf),
    Open(String),
    SaveArtifact {
        archive_id: String,
        filename: String,
        destination: PathBuf,
    },
}

pub(crate) fn sidebar(ui: &mut egui::Ui, working: bool, queued: bool) -> Option<Action> {
    ui.label(RichText::new("Clearing queue").size(18.0).strong());
    ui.add_space(9.0);
    if working {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label("Processing queue…");
        });
    }
    let work = egui::Button::new(
        RichText::new("Process queue")
            .strong()
            .color(Color32::WHITE),
    )
    .fill(ACCENT);
    if ui.add_enabled(!working && queued, work).clicked() {
        return Some(Action::Work);
    }
    if ui.button("Refresh job history").clicked() {
        return Some(Action::Refresh);
    }
    ui.add_space(12.0);
    ui.separator();
    ui.add_space(9.0);
    if ui.button("Import legacy job…").clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Legacy job export", &["json"])
            .pick_file()
    {
        return Some(Action::Import(path));
    }
    None
}

impl Panel {
    pub(crate) fn merge(&mut self, entry: Entry) {
        match self.queue.binary_search_by(|row| entry.id.cmp(&row.id)) {
            Ok(index) => {
                let previous = &self.queue[index];
                let last_event = |row: &Entry| {
                    row.state
                        .finished_at()
                        .or_else(|| row.state.started_at())
                        .unwrap_or(row.created_at)
                };
                if last_event(&entry) >= last_event(previous)
                    && (entry.state.finished_at().is_some()
                        || previous.state.finished_at().is_none())
                {
                    self.queue[index] = entry;
                }
            }
            Err(index) => self.queue.insert(index, entry),
        }
    }

    pub(crate) fn workspace(&self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Job history");
        ui.label(RichText::new("Run saved clearing jobs and return to their results. To add one, open Clearing and choose Calculation options → Queue run.").color(MUTED));
        if let Some(action) = self.queue_view(ui) {
            return Some(action);
        }
        ui.add_space(16.0);
        ui.separator();
        ui.add_space(9.0);
        ui.label(RichText::new("Legacy archives").size(18.0).strong());
        ui.label(RichText::new("Archived BEACON 6.2.4 runs").color(MUTED));
        ui.add_space(12.0);
        if self.catalogue.is_empty() {
            ui.label("Import a completed or failed job to inspect its settings and results.");
            return None;
        }
        let current = self
            .selected
            .as_ref()
            .map(|archive| archive.archive_id.as_str());
        let selected = self
            .catalogue
            .iter()
            .find(|row| Some(row.archive_id.as_str()) == current);
        let mut next = current;
        egui::ComboBox::from_id_salt("legacy-jobs")
            .selected_text(selected.map_or_else(|| "Choose an archived run".to_owned(), label))
            .show_ui(ui, |ui| {
                for row in &self.catalogue {
                    ui.selectable_value(&mut next, Some(row.archive_id.as_str()), label(row));
                }
            });
        if next != current
            && let Some(id) = next
        {
            return Some(Action::Open(id.to_owned()));
        }
        let Some(archive) = &self.selected else {
            return None;
        };
        let job = &archive.job;
        ui.add_space(12.0);
        ui.label(RichText::new(job.status.label()).strong().color(
            if job.status == Status::Failed {
                ALERT
            } else {
                ACCENT
            },
        ));
        ui.label(format!("Created {}", utc(job.created_at)));
        if let Some(time) = job.completed_at {
            ui.label(format!("Finished {}", utc(time)));
        }
        if let Some(error) = job
            .user_friendly_error
            .as_ref()
            .or(job.error_message.as_ref())
        {
            ui.label(error);
        }
        ui.add_space(8.0);
        for (title, value) in [
            ("Archived settings", &job.parameters),
            ("Archived results", &job.result),
        ] {
            if let Some(value) = value {
                egui::CollapsingHeader::new(title).show(ui, |ui| {
                    if let Ok(text) = serde_json::to_string_pretty(value) {
                        ui.monospace(text);
                    }
                });
            }
        }
        egui::CollapsingHeader::new("Archive evidence").show(ui, |ui| {
            ui.label(format!("Imported {}", utc(archive.imported_at)));
            ui.label("Archive SHA-256");
            ui.monospace(&archive.import_sha256);
            if let Some(legacy_task) = &job.celery_task_id {
                ui.label("Legacy task");
                ui.monospace(legacy_task);
            }
        });
        if !archive.artifacts.is_empty() {
            ui.add_space(12.0);
            ui.label(RichText::new("Result files").strong());
        }
        for artifact in &archive.artifacts {
            let filename = &artifact.spec.filename;
            let save = ui
                .push_id(filename, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(filename);
                        ui.button("Save a copy…")
                            .on_hover_text(&artifact.spec.sha256)
                            .clicked()
                    })
                    .inner
                })
                .inner;
            if save
                && let Some(destination) =
                    rfd::FileDialog::new().set_file_name(filename).save_file()
            {
                return Some(Action::SaveArtifact {
                    archive_id: archive.archive_id.clone(),
                    filename: filename.clone(),
                    destination,
                });
            }
        }
        None
    }

    fn queue_view(&self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Calculation jobs in this workspace").color(MUTED));
        if self.queue.is_empty() {
            ui.label("Queue a run from Clearing or queue saved inputs from Scenarios.");
            return None;
        }
        let mut action = None;
        table(
            ui,
            "clearing-queue",
            &["Job", "Inputs", "State", ""],
            self.queue.len(),
            |ui, index| {
                let row = &self.queue[index];
                ui.monospace(format!("#{}", row.id));
                let inputs = ui.label(&row.dataset_title);
                if let Some(cutoff) = row.cutoff {
                    inputs.on_hover_text(utc(cutoff));
                }
                let status = ui.label(row.state.label());
                if let State::Failed { message, .. } = &row.state {
                    status.on_hover_text(message);
                }
                ui.push_id(row.id, |ui| {
                    if matches!(row.state, State::Queued | State::Running { .. })
                        && ui.small_button("Cancel").clicked()
                    {
                        action = Some(Action::Cancel(row.id));
                    }
                    if row.state.can_retry() && ui.small_button("Retry").clicked() {
                        action = Some(Action::Retry(row.id));
                    }
                    if matches!(row.state, State::Completed { .. })
                        && ui.small_button("View result").clicked()
                    {
                        action = Some(Action::ViewResult(row.id));
                    }
                });
            },
        );
        if let Some((id, run)) = &self.result {
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Clearing job #{id}")).strong());
            result_view(ui, run);
            if ui.button("Export JSON and CSV…").clicked()
                && let Some(destination) = rfd::FileDialog::new()
                    .set_file_name("BEACON Job Result")
                    .save_file()
            {
                return Some(Action::ExportResult {
                    id: *id,
                    destination,
                });
            }
        }
        action
    }
}

fn label(row: &ArchivedJobSummary) -> String {
    format!(
        "{} #{} · {} · {}",
        row.instance,
        row.legacy_id,
        row.job_type,
        row.status.label()
    )
}

use std::path::PathBuf;

use beacon_core::legacy::jobs::{ArchivedJob, Status};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};
use crate::store::ArchivedJobSummary;

#[derive(Default)]
pub(crate) struct Panel {
    pub(crate) catalogue: Vec<ArchivedJobSummary>,
    pub(crate) selected: Option<Box<ArchivedJob>>,
}

pub(crate) enum Action {
    Import(PathBuf),
    Open(String),
    SaveArtifact {
        archive_id: String,
        filename: String,
        destination: PathBuf,
    },
}

pub(crate) fn sidebar(ui: &mut egui::Ui) -> Option<Action> {
    ui.label(RichText::new("Archived runs").size(18.0).strong());
    ui.add_space(9.0);
    let import = egui::Button::new(
        RichText::new("Import legacy job…")
            .strong()
            .color(Color32::WHITE),
    )
    .fill(ACCENT);
    if ui.add(import).clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Legacy job export", &["json"])
            .pick_file()
    {
        return Some(Action::Import(path));
    }
    None
}

impl Panel {
    pub(crate) fn workspace(&self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Job history");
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

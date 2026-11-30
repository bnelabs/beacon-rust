use std::path::PathBuf;

use beacon_core::legacy::ImportedSnapshot;
use beacon_core::legacy::exposure::ImportedExposure;
use beacon_core::parse_cutoff;
use chrono::{DateTime, Utc};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};
use crate::desktop_scenarios::table;

pub(crate) enum Action {
    Save(PathBuf),
    Verify(PathBuf),
    Restore {
        archive: PathBuf,
        destination: PathBuf,
    },
    Open(PathBuf),
    ImportLegacy(PathBuf),
    OpenLegacy(String),
    ImportExposures(PathBuf),
    FindExposures {
        source: String,
        cutoff: DateTime<Utc>,
    },
}

pub(crate) fn sidebar(ui: &mut egui::Ui) -> Option<Action> {
    ui.label(RichText::new("Workspace storage").size(18.0).strong());
    ui.add_space(9.0);
    let save = egui::Button::new(RichText::new("Save backup…").strong().color(Color32::WHITE))
        .fill(ACCENT);
    if ui.add(save).clicked()
        && let Some(path) = archive_dialog()
            .set_file_name("BEACON Workspace.beacon-backup")
            .save_file()
    {
        return Some(Action::Save(path));
    }
    if ui.button("Verify backup…").clicked()
        && let Some(path) = archive_dialog().pick_file()
    {
        return Some(Action::Verify(path));
    }
    if ui.button("Restore to new file…").clicked()
        && let Some(archive) = archive_dialog().pick_file()
        && let Some(destination) = database_dialog()
            .set_file_name("BEACON Restored Workspace.redb")
            .save_file()
    {
        return Some(Action::Restore {
            archive,
            destination,
        });
    }
    ui.separator();
    if ui.button("Open workspace…").clicked()
        && let Some(path) = database_dialog().pick_file()
    {
        return Some(Action::Open(path));
    }
    if ui.button("Import legacy export…").clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Legacy export", &["json"])
            .pick_file()
    {
        return Some(Action::ImportLegacy(path));
    }
    if ui.button("Import legacy exposures…").clicked()
        && let Some(path) = rfd::FileDialog::new()
            .add_filter("Legacy exposure export", &["json"])
            .pick_file()
    {
        return Some(Action::ImportExposures(path));
    }
    None
}

#[derive(Default)]
pub(crate) struct Exposures {
    sources: Vec<String>,
    source: String,
    cutoff: String,
    archived: Option<Box<ImportedExposure>>,
    searched: bool,
}

impl Exposures {
    pub(crate) fn new(sources: Vec<String>) -> Self {
        let source = sources.first().cloned().unwrap_or_default();
        Self {
            sources,
            source,
            cutoff: Utc::now().date_naive().to_string(),
            ..Self::default()
        }
    }

    pub(crate) fn imported(&mut self, sources: Vec<String>, archived: Box<ImportedExposure>) {
        *self = Self {
            sources,
            source: archived.manifest.source_institution.clone(),
            cutoff: archived.manifest.uploaded_at.to_rfc3339(),
            archived: Some(archived),
            searched: true,
        };
    }

    pub(crate) fn show_result(&mut self, archived: Option<Box<ImportedExposure>>) {
        self.archived = archived;
        self.searched = true;
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Legacy exposure history").size(19.0).strong());
        if self.sources.is_empty() {
            ui.label("Import a bilateral exposure archive to inspect its vintages.");
            return None;
        }
        let before = self.source.clone();
        ui.horizontal(|ui| {
            ui.label("Reporting institution");
            egui::ComboBox::from_id_salt("archived-exposure-source")
                .selected_text(&self.source)
                .show_ui(ui, |ui| {
                    for source in &self.sources {
                        ui.selectable_value(&mut self.source, source.clone(), source);
                    }
                });
        });
        let (edited, inspect) = ui
            .horizontal(|ui| {
                ui.label("Exposure as of (UTC)");
                let edited =
                    ui.add(egui::TextEdit::singleline(&mut self.cutoff).desired_width(220.0));
                let inspect = ui.button("Inspect vintage").clicked()
                    || edited.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
                (edited.changed(), inspect)
            })
            .inner;
        if self.source != before || edited {
            self.archived = None;
            self.searched = false;
        }
        let cutoff = match parse_cutoff(&self.cutoff) {
            Ok(cutoff) => cutoff,
            Err(error) => {
                ui.colored_label(ALERT, error.to_string());
                return None;
            }
        };
        if inspect {
            return Some(Action::FindExposures {
                source: self.source.clone(),
                cutoff,
            });
        }
        if let Some(archived) = &self.archived {
            exposure_view(ui, archived);
        } else if self.searched {
            ui.label("No matrix was available from this institution at the selected cutoff.");
        }
        None
    }
}

fn exposure_view(ui: &mut egui::Ui, archived: &ImportedExposure) {
    let manifest = &archived.manifest;
    let unit = archived
        .unit
        .map_or("Unit undeclared", |unit| unit.as_str());
    ui.label(format!(
        "{} institutions · {} directed edges · {unit}",
        manifest.n_institutions, manifest.n_edges
    ));
    ui.label(format!("Economic time {}", utc(manifest.economic_at())));
    ui.label(format!("Historical upload {}", utc(manifest.uploaded_at)));
    ui.label(format!("Gross notional {}", manifest.gross_notional));
    table(
        ui,
        "legacy-exposure-edges",
        &["Debtor", "Creditor", "Amount"],
        archived.liabilities.len(),
        |ui, index| {
            let edge = &archived.liabilities[index];
            ui.label(&edge.debtor);
            ui.label(&edge.creditor);
            ui.monospace(edge.amount.to_string());
        },
    );
    egui::CollapsingHeader::new("Archive evidence").show(ui, |ui| {
        ui.label(format!(
            "Imported {} · {} original rows · {} duplicate rows aggregated",
            utc(archived.imported_at),
            manifest.n_rows,
            manifest.duplicate_edges_aggregated
        ));
        ui.label("Legacy upload digest");
        ui.monospace(&manifest.content_hash);
        ui.label("Verified archived matrix SHA-256");
        ui.monospace(&archived.matrix_sha256);
    });
}

pub(crate) fn legacy_view(ui: &mut egui::Ui, snapshot: &ImportedSnapshot, cutoff: &mut String) {
    ui.label(format!("Legacy capture {}", utc(snapshot.captured_at)));
    ui.label(
        RichText::new(format!("Imported into Rust {}", utc(snapshot.imported_at)))
            .small()
            .color(MUTED),
    );
    ui.horizontal(|ui| {
        ui.label("Legacy as of (UTC)");
        ui.add(egui::TextEdit::singleline(cutoff).desired_width(175.0));
    });
    let cutoff = match parse_cutoff(cutoff) {
        Ok(cutoff) => cutoff,
        Err(error) => {
            ui.colored_label(ALERT, error.to_string());
            return;
        }
    };
    if snapshot.captured_at > cutoff {
        ui.label("This snapshot was unavailable at the selected legacy cutoff.");
        return;
    }
    for entry in &snapshot.tables {
        egui::CollapsingHeader::new(&entry.code)
            .default_open(snapshot.tables.len() == 1)
            .show(ui, |ui| {
                if let Some(review) = &entry.review {
                    ui.label(review);
                }
                if let Some(series) = &entry.series {
                    let mapping = &series.mapping;
                    ui.label(format!(
                        "{} / {} · {}",
                        mapping.provider, mapping.series_key, mapping.unit
                    ));
                    if !mapping.entity_columns.is_empty() {
                        ui.label(format!(
                            "Entity fields {}",
                            mapping.entity_columns.join(", ")
                        ));
                    }
                    let visible = series.rows.partition_point(|row| row.period <= cutoff);
                    table(
                        ui,
                        &entry.code,
                        &["Period (UTC)", "Entities", "Value"],
                        visible,
                        |ui, index| {
                            let row = &series.rows[index];
                            ui.monospace(utc(row.period));
                            ui.label(row.entities.join(" / "));
                            ui.monospace(row.value.map_or_else(
                                || "Unavailable".to_owned(),
                                |value| value.to_string(),
                            ));
                        },
                    );
                }
            });
    }
    egui::CollapsingHeader::new("Snapshot identity").show(ui, |ui| {
        ui.label("Original snapshot ID");
        ui.monospace(&snapshot.snapshot.snapshot_id);
        ui.label("Rust import SHA-256");
        ui.monospace(&snapshot.import_sha256);
    });
}

fn archive_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("BEACON backup", &["beacon-backup"])
}

fn database_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("BEACON workspace", &["redb"])
}

use std::path::PathBuf;

use beacon_core::legacy::ImportedSnapshot;
use beacon_core::parse_cutoff;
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
    None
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

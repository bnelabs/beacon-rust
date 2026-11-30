use std::path::PathBuf;

use eframe::egui::{self, Color32, RichText};

use crate::desktop::ACCENT;

pub(crate) enum Action {
    Save(PathBuf),
    Verify(PathBuf),
    Restore {
        archive: PathBuf,
        destination: PathBuf,
    },
    Open(PathBuf),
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
    None
}

fn archive_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("BEACON backup", &["beacon-backup"])
}

fn database_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter("BEACON workspace", &["redb"])
}

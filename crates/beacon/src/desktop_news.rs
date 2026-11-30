use beacon_core::news::{SOURCE, SOURCE_PAGE, View};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{MUTED, panel, primary_button, utc};

#[derive(Default)]
pub(crate) struct Panel {
    cutoff: String,
    view: Option<View>,
}

pub(crate) enum Action {
    Inspect(String),
    Refresh,
}

impl Panel {
    pub(crate) fn update(&mut self, view: View, refreshed: bool) {
        if refreshed {
            self.cutoff.clear();
        }
        self.view = Some(view);
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Official releases").size(18.0).strong());
        ui.add_space(6.0);
        if ui.add(primary_button("Refresh releases")).clicked() {
            return Some(Action::Refresh);
        }
        ui.label(
            RichText::new("Downloads headlines from the Federal Reserve Board.")
                .small()
                .color(MUTED),
        );
        ui.add_space(8.0);
        ui.separator();
        let label = ui.label(RichText::new("What was known by").strong());
        let date = ui
            .add(
                egui::TextEdit::singleline(&mut self.cutoff)
                    .desired_width(f32::INFINITY)
                    .hint_text("Now or YYYY-MM-DD"),
            )
            .labelled_by(label.id);
        ui.label(
            RichText::new("Leave blank for now, or enter a date in UTC.")
                .small()
                .color(MUTED),
        );
        let enter = date.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        if ui.button("Show saved releases").clicked() || enter {
            return Some(Action::Inspect(self.cutoff.clone()));
        }
        ui.add_space(8.0);
        ui.hyperlink_to("Federal Reserve feed information", SOURCE_PAGE);
        None
    }

    pub(crate) fn workspace(&self, ui: &mut egui::Ui) {
        ui.heading("News and releases");
        ui.label(
            RichText::new(
                "Read monetary policy announcements and see when BEACON first received them.",
            )
            .color(MUTED),
        );
        let Some(view) = &self.view else {
            return;
        };
        ui.add_space(6.0);
        ui.label(
            RichText::new(format!(
                "Known by {}",
                view.known_by.format("%d %b %Y, %H:%M UTC")
            ))
            .color(MUTED),
        )
        .on_hover_text(utc(view.known_by));
        if view.releases.is_empty() {
            ui.add_space(9.0);
            ui.label("No releases were saved by this date.");
            ui.label(RichText::new("Refresh to download releases, or choose a later date to check your saved headlines.").color(MUTED));
            return;
        }
        ui.add_space(9.0);
        ui.label(RichText::new(SOURCE).strong().color(MUTED));
        for release in view.releases.iter().take(25) {
            panel(Color32::WHITE).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.hyperlink_to(
                    RichText::new(&release.headline.title).size(17.0).strong(),
                    &release.headline.url,
                );
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Published {}",
                            release.headline.published_at.format("%d %b %Y, %H:%M UTC")
                        ))
                        .small()
                        .color(MUTED),
                    )
                    .on_hover_text(utc(release.headline.published_at));
                    ui.label(
                        RichText::new(format!(
                            "First received {}",
                            release.first_seen_at.format("%d %b %Y, %H:%M UTC")
                        ))
                        .small()
                        .color(MUTED),
                    )
                    .on_hover_text(utc(release.first_seen_at));
                });
            });
            ui.add_space(5.0);
        }
        if view.releases.len() > 25 {
            ui.label(RichText::new("Showing the 25 most recent releases. Choose an earlier date to read older entries.").color(MUTED));
        }
    }
}

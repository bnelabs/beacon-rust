use std::path::PathBuf;

use beacon_core::bea::{self, Archive, Clock, View};
use chrono::Utc;
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, primary_button};

pub(crate) enum Action {
    Refresh,
    Import(PathBuf),
    Export(View, PathBuf, bool),
}

#[derive(Default)]
pub(crate) struct Panel {
    archive: Archive,
    view: Option<View>,
    cutoff: String,
    quarter: String,
    local: bool,
    error: Option<String>,
}

impl Panel {
    pub(crate) fn update(&mut self, archive: Archive) {
        self.archive = archive;
        self.show_estimates();
    }

    fn show_estimates(&mut self) {
        self.error = None;
        if self.archive.is_empty() {
            self.view = None;
            return;
        }
        let cutoff = if self.cutoff.trim().is_empty() {
            Ok(Utc::now())
        } else {
            beacon_core::parse_cutoff(&self.cutoff)
        };
        let clock = if self.local {
            Clock::Local
        } else {
            Clock::Public
        };
        let quarter = self.quarter.trim();
        match cutoff.and_then(|cutoff| {
            self.archive
                .as_of(cutoff, clock, (!quarter.is_empty()).then_some(quarter))
        }) {
            Ok(view) => self.view = Some(view),
            Err(error) => {
                self.view = None;
                self.error = Some(error.to_string());
            }
        }
    }

    pub(crate) fn sidebar(&self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("BEA data");
        ui.label(
            RichText::new("Quarterly US output and income from the Bureau of Economic Analysis.")
                .small()
                .color(MUTED),
        );
        if ui
            .add(primary_button("Refresh official workbook"))
            .clicked()
        {
            return Some(Action::Refresh);
        }
        if ui.button("Import a workbook…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("BEA workbook or verified copy", &["xlsx", "json"])
                .pick_file()
        {
            return Some(Action::Import(path));
        }
        ui.hyperlink_to("Publisher and workbook", bea::SOURCE_URL);
        None
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("US output and income");
        ui.label("See how estimates of gross domestic product (GDP) and gross domestic income (GDI) changed after each release.");
        ui.add_space(8.0);
        if self.archive.is_empty() {
            ui.label("Refresh the official workbook or import it from a file to get started.");
            return None;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Known by (UTC)");
            ui.add(
                egui::TextEdit::singleline(&mut self.cutoff)
                    .desired_width(195.0)
                    .hint_text("Now or YYYY-MM-DD"),
            );
            ui.label("Quarter");
            ui.add(
                egui::TextEdit::singleline(&mut self.quarter)
                    .desired_width(93.0)
                    .hint_text("All quarters"),
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.local, false, "BEA publication");
            ui.selectable_value(&mut self.local, true, "Workspace receipt");
            if ui.add(primary_button("Show estimates")).clicked() {
                self.show_estimates();
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(ALERT, error);
        }
        let view = self.view.as_ref()?;
        let clock = if view.clock == Clock::Public {
            "BEA publication"
        } else {
            "Workspace receipt"
        };
        ui.label(
            RichText::new(format!(
                "{} estimates · {} · {}",
                view.releases.len(),
                clock,
                view.cutoff.format("%Y-%m-%d %H:%M:%S UTC")
            ))
            .small()
            .color(MUTED),
        );
        if view.releases.is_empty() {
            ui.label("No estimates were available for that selection.");
            return None;
        }
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for (caption, extension) in [("Save CSV…", "csv"), ("Save JSON…", "json")] {
                if ui.button(caption).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("BEA estimates", &[extension])
                        .set_file_name(format!("beacon-bea-estimates.{extension}"))
                        .save_file()
                {
                    action = Some(Action::Export(view.clone(), path, extension == "csv"));
                }
            }
        });

        for row in &view.releases {
            let entry = &row.release;
            let release = &entry.release;
            ui.group(|ui| {
                ui.strong(format!("{} · {} estimate · {}", release.quarter, release.stage.label(), release.released_on));
                ui.colored_label(ACCENT, format!("Real GDP growth {:+.1}% annualized", release.real_gdp_growth_annualized_pct));
                ui.label(format!("GDP in current dollars · USD {:.1} billion", release.gdp_usd_billions));
                if let Some(value) = release.gdi_usd_billions {
                    ui.label(format!("GDI in current dollars · USD {value:.1} billion"));
                }
                if let Some(growth) = release.real_gdi_growth_annualized_pct {
                    ui.label(format!("Real GDI growth {growth:+.1}% annualized"));
                }
                if let Some(note) = release.note {
                    ui.label(note.label());
                }
                ui.push_id((&release.quarter, release.released_on), |ui| {
                    ui.collapsing("Release and receipt details", |ui| {
                        ui.label(format!("Public by {}", row.public_by.format("%Y-%m-%d %H:%M:%S UTC")));
                        if let Some(source) = row.announcement_url {
                            ui.hyperlink_to("Timed BEA announcement", source);
                        } else {
                            ui.label("The workbook gives a date. BEACON uses the following midnight in New York.");
                        }
                        ui.label(format!("First seen in this workspace {}", entry.first_seen_at.format("%Y-%m-%d %H:%M:%S UTC")));
                        ui.label(format!("Workbook read {}", entry.workbook_read_at.format("%Y-%m-%d %H:%M:%S UTC")));
                        ui.label(format!("Workbook last updated {}", entry.workbook_updated_on));
                        ui.label("Workbook SHA-256");
                        ui.monospace(&entry.source_sha256);
                    });
                });
            });
        }
        ui.collapsing("View checksum and source terms", |ui| {
            ui.monospace(&view.input_sha256);
            ui.hyperlink_to("BEA reuse policy", view.terms_url);
        });
        action
    }
}

use beacon_core::filings::{Cik, GUIDE_URL, Origin, View};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{MUTED, panel, primary_button, utc};

const PAGE_SIZE: usize = 30;

pub(crate) enum Action {
    Inspect { company: String, cutoff: String },
    Import { older: Option<Cik> },
    Refresh { company: Cik, older: Option<String> },
}

pub(crate) struct Panel {
    company: String,
    cutoff: String,
    view: Option<View>,
    rows: usize,
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            company: String::new(),
            cutoff: String::new(),
            view: None,
            rows: PAGE_SIZE,
        }
    }
}

impl Panel {
    pub(crate) fn update(&mut self, view: View, collected: bool) {
        if collected {
            self.cutoff.clear();
        }
        if let Some(company) = view.selected {
            self.company = company.to_string();
        }
        self.rows = PAGE_SIZE;
        self.view = Some(view);
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Company filings").size(18.0).strong());
        let label = ui.label("Company ID (CIK)");
        let company = ui
            .add(
                egui::TextEdit::singleline(&mut self.company)
                    .desired_width(f32::INFINITY)
                    .hint_text("For example, 19617"),
            )
            .labelled_by(label.id);
        ui.hyperlink_to(
            "Find a company on EDGAR",
            "https://www.sec.gov/edgar/search/",
        );
        if let Some(view) = &self.view
            && !view.companies.is_empty()
        {
            egui::ComboBox::from_id_salt("sec-saved-company")
                .selected_text("Choose a saved company")
                .show_ui(ui, |ui| {
                    for issuer in &view.companies {
                        ui.selectable_value(
                            &mut self.company,
                            issuer.cik.to_string(),
                            &issuer.name,
                        );
                    }
                });
        }
        if let Ok(company) = self.company.parse::<Cik>() {
            if ui.add(primary_button("Check EDGAR")).clicked() {
                return Some(Action::Refresh {
                    company,
                    older: None,
                });
            }
            ui.hyperlink_to("Open the company JSON at EDGAR", company.submissions_url());
        }
        if ui.button("Import company JSON").clicked() {
            return Some(Action::Import { older: None });
        }
        ui.add_space(8.0);
        ui.separator();
        let label = ui.label("What was known by");
        let cutoff = ui
            .add(
                egui::TextEdit::singleline(&mut self.cutoff)
                    .desired_width(f32::INFINITY)
                    .hint_text("Now or YYYY-MM-DD"),
            )
            .labelled_by(label.id);
        if ui.button("Show saved filings").clicked()
            || ((company.lost_focus() || cutoff.lost_focus())
                && ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            return Some(Action::Inspect {
                company: self.company.clone(),
                cutoff: self.cutoff.clone(),
            });
        }
        ui.hyperlink_to("EDGAR file guide", GUIDE_URL);
        None
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("SEC company filings");
        ui.label(
            RichText::new("Read annual, quarterly and event reports, including amendments.")
                .color(MUTED),
        );
        let view = self.view.as_ref()?;
        let Some(company) = view
            .companies
            .iter()
            .find(|company| Some(company.cik) == view.selected)
        else {
            ui.add_space(8.0);
            ui.label("Choose a company on EDGAR or import its JSON file to get started.");
            return None;
        };
        ui.add_space(12.0);
        ui.label(RichText::new(&company.name).size(18.0).strong());
        ui.label(
            RichText::new(format!(
                "{} filings · Known by {}",
                view.filings.len(),
                utc(view.known_by)
            ))
            .color(MUTED),
        );
        if !view.older_files.is_empty() {
            let response = egui::CollapsingHeader::new("Older filings").show(ui, |ui| {
                ui.label("EDGAR lists these additional files for this company.");
                if ui.button("Import an older JSON file").clicked() {
                    return Some(Action::Import {
                        older: Some(company.cik),
                    });
                }
                for source in &view.older_files {
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(
                            format!("{} to {}", source.block.from, source.block.through),
                            &source.url,
                        );
                        ui.label(if source.saved {
                            "Saved"
                        } else {
                            "Available from EDGAR"
                        });
                    });
                    if !source.saved
                        && ui
                            .button(format!("Check file {}", source.block.name))
                            .clicked()
                    {
                        return Some(Action::Refresh {
                            company: company.cik,
                            older: Some(source.block.name.clone()),
                        });
                    }
                }
                None
            });
            if let Some(action) = response.body_returned.flatten() {
                return Some(action);
            }
        }
        if view.filings.is_empty() {
            ui.label("There are no supported filings in the files saved by this cutoff.");
        }
        for row in view.filings.iter().take(self.rows) {
            ui.add_space(6.0);
            panel(Color32::WHITE).show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                let filing = &row.filing;
                ui.hyperlink_to(
                    RichText::new(format!("{} · {}", filing.form, filing.filed_on))
                        .size(16.0)
                        .strong(),
                    &row.index_url,
                );
                ui.horizontal_wrapped(|ui| {
                    if let Some(period) = filing.period_end {
                        ui.label(format!("Period ended {period}"));
                    }
                    ui.label(format!("First received {}", utc(row.receipt.first_seen_at)));
                });
                egui::CollapsingHeader::new("Record details")
                    .id_salt(&filing.accession)
                    .show(ui, |ui| {
                        ui.monospace(&filing.accession);
                        if let Some(accepted) = filing.accepted_at {
                            ui.label(format!("EDGAR accepted {}", utc(accepted)));
                        }
                        ui.label(match row.receipt.origin {
                            Origin::OfficialDownload => "Downloaded from EDGAR",
                            Origin::ImportedFile => "Imported from a file",
                        });
                        ui.label("Source checksum");
                        ui.monospace(&row.receipt.response_sha256);
                    });
            });
        }
        if view.filings.len() > self.rows && ui.button("Show more filings").clicked() {
            self.rows = self.rows.saturating_add(PAGE_SIZE);
        }
        None
    }
}

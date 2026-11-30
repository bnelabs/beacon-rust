use std::path::PathBuf;

use beacon_core::layered::{DefaultCause, LayeredRun};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};

pub enum Action {
    Run(Option<PathBuf>),
    Save(PathBuf),
}

#[derive(Default)]
pub struct Panel {
    pub run: Option<Box<LayeredRun>>,
    selected_layer: usize,
}

impl Panel {
    pub fn show_run(&mut self, run: Box<LayeredRun>) {
        self.run = Some(run);
        self.selected_layer = 0;
    }

    pub fn sidebar(&self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Seniority").size(18.0).strong());
        ui.add_space(9.0);
        let example = egui::Button::new(
            RichText::new("Run seniority example")
                .strong()
                .color(Color32::WHITE),
        )
        .fill(ACCENT);
        if ui.add(example).clicked() {
            return Some(Action::Run(None));
        }
        if ui.button("Open scenario JSON…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open layered scenario")
                .add_filter("JSON scenario", &["json"])
                .pick_file()
        {
            return Some(Action::Run(Some(path)));
        }
        if self.run.is_some()
            && ui.button("Export JSON…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Save layered result")
                .set_file_name("BEACON Layered Result.json")
                .add_filter("JSON", &["json"])
                .save_file()
        {
            return Some(Action::Save(path));
        }
        None
    }

    pub fn workspace(&mut self, ui: &mut egui::Ui) {
        let Some(run) = &self.run else {
            ui.heading("Layered clearing");
            ui.label("See how a shortfall moves through secured, margin and unsecured claims. Run the synthetic example or open a declared scenario.");
            return;
        };
        ui.label(
            RichText::new(run.inputs.data_kind.to_string())
                .color(ACCENT)
                .strong(),
        );
        ui.heading(&run.inputs.title);
        let result = &run.result;
        ui.label(
            RichText::new(format!(
                "Shortfall {:.2} {}",
                result.total_shortfall, run.inputs.unit
            ))
            .size(27.0)
            .strong(),
        );
        let (state, color) = if result.converged {
            ("Converged", ACCENT)
        } else {
            ("Did not converge", ALERT)
        };
        ui.colored_label(
            color,
            format!(
                "{state} in {} iterations · max residual {:.3e}",
                result.iterations, result.residual_max_abs
            ),
        );
        ui.add_space(7.0);
        ui.label(RichText::new("Institutions").size(18.0).strong());
        let institutions = &result.institutions;
        table(
            ui,
            "institution-settlement",
            &["Institution", "Owes", "Pays", "Shortfall", "Default cause"],
            institutions.len(),
            |ui, i| {
                let row = &institutions[i];
                ui.label(&row.institution);
                amount(ui, row.nominal);
                amount(ui, row.paid);
                amount(ui, row.shortfall);
                match row.default_cause {
                    Some(DefaultCause::Insolvency) => ui.colored_label(ALERT, "Insolvency"),
                    Some(DefaultCause::Illiquidity) => ui.colored_label(ALERT, "Illiquidity"),
                    None => ui.label("—"),
                };
            },
        );
        ui.add_space(8.0);
        egui::CollapsingHeader::new("Layer settlement").show(ui, |ui| {
            egui::ComboBox::from_id_salt("layer")
                .selected_text(&result.layers[self.selected_layer].id)
                .show_ui(ui, |ui| {
                    for (index, layer) in result.layers.iter().enumerate() {
                        ui.selectable_value(&mut self.selected_layer, index, &layer.id);
                    }
                });
            let layer = &result.layers[self.selected_layer];
            ui.label(format!(
                "Priority {} · equal priorities share payments pro rata",
                layer.seniority
            ));
            table(
                ui,
                "layer-settlement",
                &["Debtor", "Creditor", "Owes", "Pays", "Loss"],
                layer.liabilities.len(),
                |ui, i| {
                    let edge = &layer.liabilities[i];
                    ui.label(&edge.debtor);
                    ui.label(&edge.creditor);
                    amount(ui, edge.nominal);
                    amount(ui, edge.paid);
                    amount(ui, edge.loss);
                },
            );
        });
        egui::CollapsingHeader::new("Inputs and solver").show(ui, |ui| {
            ui.label(&run.inputs.source);
            ui.label(format!("Declared as-of time {}", utc(run.inputs.as_of)));
            ui.label(&run.solver_version);
            ui.label(format!(
                "Absolute tolerance {:.3e} · relative tolerance {:.3e} · cap {}",
                run.settings.absolute_tolerance,
                run.settings.relative_tolerance,
                run.settings.max_iterations
            ));
            ui.label("Input SHA-256");
            ui.monospace(&run.input_digest);
        });
    }
}

fn amount(ui: &mut egui::Ui, value: f64) {
    ui.monospace(format!("{value:.2}"))
        .on_hover_text(value.to_string());
}

fn table(
    ui: &mut egui::Ui,
    id: &str,
    headings: &[&str],
    rows: usize,
    mut row: impl FnMut(&mut egui::Ui, usize),
) {
    egui::ScrollArea::both()
        .id_salt(id)
        .max_height(235.0)
        .show_rows(ui, 19.0, rows + 1, |ui, visible| {
            egui::Grid::new((id, "grid"))
                .striped(true)
                .spacing([17.0, ui.spacing().item_spacing.y])
                .show(ui, |ui| {
                    for index in visible {
                        if index == 0 {
                            for heading in headings {
                                ui.label(RichText::new(*heading).small().strong().color(MUTED));
                            }
                        } else {
                            row(ui, index - 1);
                        }
                        ui.end_row();
                    }
                });
        });
}

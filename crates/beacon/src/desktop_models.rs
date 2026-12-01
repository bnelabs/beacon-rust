use std::path::PathBuf;

use beacon_core::calibration;
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, MUTED, panel, primary_button};
use crate::desktop_scenarios;
use crate::model_inventory::{Availability, CARDS};

#[derive(Default)]
pub(crate) struct Panel {
    chosen: usize,
    pub(crate) forecast: crate::desktop_outlook::Panel,
    pub(crate) monthly: crate::desktop_monthly::Panel,
    pub(crate) saved_fit: Option<Box<calibration::Report>>,
}

pub(crate) enum Action {
    Fit,
    Liquidity,
    RepoLiquidity,
    Forecast(crate::desktop_outlook::Action),
    Monthly(crate::desktop_monthly::Action),
    OpenSaved(PathBuf),
    BrowseHuggingFace,
}

impl Panel {
    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        if ui.add(primary_button("Train liquidity models")).clicked() {
            return Some(Action::Liquidity);
        }
        ui.add_space(9.0);
        ui.label(RichText::new("Model inventory").size(18.0).strong());
        ui.add_space(9.0);
        for (index, card) in CARDS.iter().enumerate() {
            ui.selectable_value(&mut self.chosen, index, card.name);
        }
        ui.add_space(12.0);
        ui.button("Browse Hugging Face models")
            .clicked()
            .then_some(Action::BrowseHuggingFace)
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let card = &CARDS[self.chosen];
        let available = card.availability == Availability::FitLocally;
        ui.heading(card.name);
        ui.label(
            RichText::new(card.availability.label())
                .color(if available { ACCENT } else { MUTED })
                .strong(),
        );
        ui.label(card.purpose);
        if card.id == "three-indicator-study" {
            return self.forecast.show(ui).map(Action::Forecast);
        }
        if card.id == "monthly-tree-workbench" {
            return self.monthly.show(ui).map(Action::Monthly);
        }
        let mut action = None;
        if matches!(card.id, "funding-neighbors" | "funding-isolation-forest")
            && ui.add(primary_button("Open funding data")).clicked()
        {
            return Some(Action::Liquidity);
        }
        if card.id == "us-repo-funding-forest"
            && ui.add(primary_button("Compare repo balances")).clicked()
        {
            return Some(Action::RepoLiquidity);
        }
        if card.id == "weekly-us-funding"
            && ui.add(primary_button("Open funding workbench")).clicked()
        {
            return Some(Action::Liquidity);
        }
        if card.id == "price-impact" {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(primary_button("Open scenario calibration"))
                    .clicked()
                {
                    action = Some(Action::Fit);
                }
                if ui.button("Open saved fit…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .set_title("Open a BEACON price fit")
                        .add_filter("Saved fit (JSON)", &["json"])
                        .pick_file()
                {
                    action = Some(Action::OpenSaved(path));
                }
            });
        }
        if action.is_some() {
            return action;
        }
        ui.add_space(8.0);
        panel(Color32::WHITE).show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            for (heading, text) in [
                ("How it works", card.method),
                ("Data used to fit it", card.training_data),
                ("How it performed", card.evaluation),
                ("Limits", card.limitations),
                ("Where it runs", card.compute),
            ] {
                ui.label(RichText::new(heading).strong());
                ui.label(text);
                ui.add_space(6.0);
            }
            egui::CollapsingHeader::new("Version and source")
                .id_salt(card.id)
                .show(ui, |ui| {
                    ui.monospace(card.version);
                    ui.hyperlink_to("Read the source", card.reference);
                });
        });
        if card.id == "price-impact"
            && let Some(report) = &self.saved_fit
        {
            ui.add_space(12.0);
            desktop_scenarios::calibration_result(ui, report);
        }
        None
    }
}

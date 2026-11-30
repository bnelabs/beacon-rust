use std::sync::OnceLock;

use beacon_core::estimation::{FitStatus, Inputs, Run};
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};
use crate::desktop_network::{Example, NetworkView, Panel};
use crate::desktop_scenarios::{amount, table};

static EXAMPLE_INPUT: OnceLock<Option<Inputs>> = OnceLock::new();

pub(crate) fn estimation_result(
    ui: &mut egui::Ui,
    run: &Run,
    selected: &mut usize,
    map: &mut Panel,
) {
    let input = &run.inputs;
    ui.label(RichText::new("Estimated exposures").color(ACCENT).strong());
    ui.heading(&input.title);
    ui.label(format!(
        "{} aggregate inputs · {}",
        input.aggregates_kind, input.unit
    ));
    if run.balance.unmatched_total > run.balance.effective_tolerance {
        ui.colored_label(
            ALERT,
            format!(
                "Aggregate gap {:.2} {} · scaled to {:.2} {}",
                run.balance.unmatched_total, input.unit, run.balance.matched_total, input.unit
            ),
        );
    }
    let methods = [
        ("Maximum entropy", &run.maximum_entropy),
        ("Sparse allocation", &run.sparse),
    ];
    ui.add_space(6.0);
    table(
        ui,
        "completion-comparison",
        &["Completion", "Links", "Shortfall", "Balance residual"],
        methods.len(),
        |ui, index| {
            let (name, estimate) = methods[index];
            ui.label(name);
            ui.monospace(estimate.liabilities.len().to_string());
            match estimate.clearing.as_ref().filter(|result| result.converged) {
                Some(clearing) => amount(ui, clearing.total_shortfall),
                None => {
                    ui.colored_label(MUTED, "Unavailable");
                }
            }
            match (estimate.marginal_residual, estimate.status) {
                (Some(residual), FitStatus::Reconciled) => {
                    ui.monospace(format!("{residual:.2e}"));
                }
                (Some(residual), _) => {
                    ui.colored_label(ALERT, format!("{residual:.2e} · unsettled"));
                }
                (None, _) => {
                    ui.colored_label(ALERT, "Self-link would be required");
                }
            }
        },
    );
    ui.add_space(7.0);
    ui.label(RichText::new("Structural sensitivity").size(18.0).strong());
    match &run.structural_bands {
        Some(bands) => {
            ui.label(format!("{} balanced, settled draws", run.draws.len()));
            table(
                ui,
                "structural-bands",
                &["Percentile", "Shortfall", "Default count"],
                bands.len(),
                |ui, index| {
                    let band = &bands[index];
                    ui.monospace(format!("P{}", band.percentile));
                    amount(ui, band.total_shortfall);
                    amount(ui, band.default_count);
                },
            );
        }
        None => {
            let settled = run
                .draws
                .iter()
                .filter(|draw| draw.total_shortfall.is_some())
                .count();
            ui.colored_label(
                ALERT,
                format!(
                    "Bands unavailable · {settled} of {} requested draws settled",
                    run.settings.draws
                ),
            );
        }
    }
    ui.horizontal(|ui| {
        ui.label("View links");
        egui::ComboBox::from_id_salt("completion-kind")
            .selected_text(methods[*selected].0)
            .show_ui(ui, |ui| {
                for (index, (label, _)) in methods.iter().enumerate() {
                    ui.selectable_value(selected, index, *label);
                }
            });
    });
    let (method, estimate) = methods[*selected];
    let revision = format!("{}:{method}", run.scenario_digest);
    let example = EXAMPLE_INPUT
        .get_or_init(|| Inputs::example().ok())
        .as_ref()
        .is_some_and(|example| example == input)
        .then_some(Example::Estimation);
    map.show(
        ui,
        "estimated-exposure-map",
        NetworkView {
            scope: &run.input_digest,
            revision: &revision,
            as_of: input.as_of,
            unit: input.unit,
            links: &estimate.liabilities,
            example,
        },
    );
    egui::CollapsingHeader::new("Estimated liabilities").show(ui, |ui| {
        table(
            ui,
            "estimated-liabilities",
            &["Debtor", "Creditor", "Estimated amount"],
            estimate.liabilities.len(),
            |ui, i| {
                let edge = &estimate.liabilities[i];
                ui.label(&edge.debtor);
                ui.label(&edge.creditor);
                amount(ui, edge.amount);
            },
        );
    });
    egui::CollapsingHeader::new("Aggregates, endowments and solver").show(ui, |ui| {
        ui.label(&input.source);
        ui.label(format!("Declared as-of time {}", utc(input.as_of)));
        ui.label(format!(
            "Balance tolerance {:.3e} {}",
            run.balance.effective_tolerance, input.unit
        ));
        ui.label(format!(
            "Draw seed {} · concentration {}",
            run.settings.seed, run.settings.concentration
        ));
        ui.label(&run.solver_version);
        let institutions = &run.balance.institutions;
        table(
            ui,
            "estimated-marginals",
            &[
                "Institution",
                "Claims target",
                "Obligations target",
                "Stressed endowment",
            ],
            institutions.len(),
            |ui, i| {
                let institution = &institutions[i];
                ui.label(&institution.id);
                amount(ui, institution.asset_target);
                amount(ui, institution.obligation_target);
                amount(ui, institution.endowment_after_shock);
            },
        );
        ui.label("Input SHA-256");
        ui.monospace(&run.input_digest);
    });
}

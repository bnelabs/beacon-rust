use std::path::PathBuf;
use std::sync::Arc;

use beacon_core::calibration;
use beacon_core::fire_sale::{Outcome, Run as FireSaleRun};
use beacon_core::funding::{Driver, Outcome as FundingOutcome, Run as FundingRun};
use beacon_core::layered::DefaultCause;
use beacon_core::portfolio;
use beacon_core::regulatory::{Ratio, Run as RegulatoryRun, Threshold};
pub use beacon_core::scenario::Report;
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, utc};
use crate::desktop_estimation::estimation_result;
use crate::{desktop_network, desktop_portfolio};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Layered,
    FireSale,
    Funding,
    Regulatory,
    Estimation,
    Calibration,
    Portfolio,
}

impl Kind {
    fn label(self) -> &'static str {
        match self {
            Self::Layered => "Payment priority",
            Self::FireSale => "Forced sales (fire sales)",
            Self::Funding => "Funding and margin",
            Self::Regulatory => "Balance sheet stress",
            Self::Estimation => "Estimate missing links",
            Self::Calibration => "Fit price impact",
            Self::Portfolio => "Portfolio overlap",
        }
    }
}

pub enum Action {
    Run(Kind, Option<PathBuf>),
    RunCalibrated { input: PathBuf, fit: PathBuf },
    OpenCase(PathBuf),
    QueueCase(PathBuf),
    Save { path: PathBuf, inputs: bool },
    RecheckPortfolio(Box<portfolio::Case>),
    SavePortfolioPairs(PathBuf),
}

#[derive(Default)]
pub struct Panel {
    pub run: Option<Arc<Report>>,
    kind: Kind,
    selected_detail: usize,
    network_map: desktop_network::Panel,
    portfolio: desktop_portfolio::Panel,
}

impl Panel {
    pub(crate) fn show_price_fitting(&mut self) {
        if self.kind != Kind::Calibration {
            self.kind = Kind::Calibration;
            self.run = None;
            self.selected_detail = 0;
        }
    }

    pub fn show_run(&mut self, run: Report) {
        self.kind = match &run {
            Report::Priority(_) => Kind::Layered,
            Report::ForcedSales(_) => Kind::FireSale,
            Report::Funding(_) => Kind::Funding,
            Report::Regulatory(_) => Kind::Regulatory,
            Report::EstimatedLinks(_) => Kind::Estimation,
            Report::PriceFit(_) => Kind::Calibration,
            Report::PortfolioOverlap(_) => Kind::Portfolio,
        };
        if let Report::PortfolioOverlap(report) = &run {
            self.portfolio.update(report);
        }
        self.run = Some(Arc::new(run));
        self.selected_detail = 0;
    }

    pub fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Scenario models").size(18.0).strong());
        ui.add_space(9.0);
        let previous = self.kind;
        egui::ComboBox::from_id_salt("scenario-kind")
            .selected_text(self.kind.label())
            .show_ui(ui, |ui| {
                for kind in [
                    Kind::Layered,
                    Kind::FireSale,
                    Kind::Funding,
                    Kind::Regulatory,
                    Kind::Estimation,
                    Kind::Portfolio,
                    Kind::Calibration,
                ] {
                    ui.selectable_value(&mut self.kind, kind, kind.label());
                }
            });
        if previous != self.kind {
            self.run = None;
        }
        let (example_label, filename) = match self.kind {
            Kind::Layered => ("Try payment priority", "BEACON Layered Result.json"),
            Kind::FireSale => ("Run fire-sale example", "BEACON Fire Sale Result.json"),
            Kind::Funding => ("Run funding example", "BEACON Funding Result.json"),
            Kind::Regulatory => (
                "Run balance sheet example",
                "BEACON Balance Sheet Result.json",
            ),
            Kind::Estimation => ("Run estimation example", "BEACON Estimated Network.json"),
            Kind::Calibration => ("Fit the sample prices", "BEACON Price Impact Fit.json"),
            Kind::Portfolio => (
                "Run the June 2025 EBA study",
                "BEACON Portfolio Overlap.json",
            ),
        };
        let example =
            egui::Button::new(RichText::new(example_label).strong().color(Color32::WHITE))
                .fill(ACCENT);
        if ui.add(example).clicked() {
            return Some(Action::Run(self.kind, None));
        }
        let open_label = match self.kind {
            Kind::Calibration => "Open sale history…",
            Kind::Portfolio => "Open portfolio JSON…",
            _ => "Open scenario JSON…",
        };
        if ui.button(open_label).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open scenario")
                .add_filter("JSON scenario", &["json"])
                .pick_file()
        {
            return Some(Action::Run(self.kind, Some(path)));
        }
        if ui.button("Open saved inputs…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Open saved scenario inputs")
                .add_filter("BEACON scenario case", &["json"])
                .pick_file()
        {
            return Some(Action::OpenCase(path));
        }
        if ui.button("Queue saved inputs…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .set_title("Queue saved scenario inputs")
                .add_filter("BEACON scenario case", &["json"])
                .pick_file()
        {
            return Some(Action::QueueCase(path));
        }
        if self.kind == Kind::FireSale
            && ui.button("Run with saved price fit…").clicked()
            && let Some(input) = rfd::FileDialog::new()
                .set_title("Open a fire-sale scenario")
                .add_filter("JSON", &["json"])
                .pick_file()
            && let Some(fit) = rfd::FileDialog::new()
                .set_title("Open a saved price-impact fit")
                .add_filter("JSON", &["json"])
                .pick_file()
        {
            return Some(Action::RunCalibrated { input, fit });
        }
        if self.run.is_some() {
            let save = ui
                .horizontal_wrapped(|ui| {
                    if ui.button("Save result…").clicked() {
                        Some((false, "Save scenario result", filename))
                    } else if ui.button("Save inputs…").clicked() {
                        Some((true, "Save scenario inputs", "BEACON Scenario Inputs.json"))
                    } else {
                        None
                    }
                })
                .inner;
            if let Some((inputs, title, name)) = save
                && let Some(path) = rfd::FileDialog::new()
                    .set_title(title)
                    .set_file_name(name)
                    .add_filter("JSON", &["json"])
                    .save_file()
            {
                return Some(Action::Save { path, inputs });
            }
        }
        if let Some(Report::PortfolioOverlap(report)) = self.run.as_deref() {
            if ui.button("Export pair CSV…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Portfolio comparison", &["csv"])
                    .set_file_name("BEACON Portfolio Pairs.csv")
                    .save_file()
            {
                return Some(Action::SavePortfolioPairs(path));
            }
            if let Some(case) = self.portfolio.sidebar(ui, report) {
                return Some(Action::RecheckPortfolio(Box::new(case)));
            }
        }
        None
    }

    pub fn workspace(&mut self, ui: &mut egui::Ui) {
        let run = match self.run.as_deref() {
            Some(Report::Priority(run)) => run,
            Some(Report::ForcedSales(run)) => {
                fire_sale_result(ui, run, &mut self.selected_detail);
                return;
            }
            Some(Report::Funding(run)) => {
                funding_result(ui, run, &mut self.selected_detail);
                return;
            }
            Some(Report::Regulatory(run)) => {
                balance_sheet_result(ui, run, &mut self.selected_detail);
                return;
            }
            Some(Report::EstimatedLinks(run)) => {
                estimation_result(ui, run, &mut self.selected_detail, &mut self.network_map);
                return;
            }
            Some(Report::PriceFit(report)) => {
                calibration_result(ui, report);
                return;
            }
            Some(Report::PortfolioOverlap(report)) => {
                self.portfolio.workspace(ui, report);
                return;
            }
            None => {
                ui.heading(self.kind.label());
                ui.label(match self.kind {
                    Kind::Layered => "See who gets paid first when a bank owes more than it can pay.",
                    Kind::FireSale => "See how urgent asset sales can lower prices and leave other banks short.",
                    Kind::Funding => "See how missed payments and higher collateral requirements can shrink what a bank can finance.",
                    Kind::Regulatory => "Compare a bank’s reserves, funding and leverage before and after a loss.",
                    Kind::Estimation => "Estimate who owes whom when you know each bank’s totals. Compare how different estimates affect payments.",
                    Kind::Calibration => "Estimate how much a sale changes the price, then check the estimate against later sales.",
                    Kind::Portfolio => "Compare shared holdings using the published June 2025 EBA study or one dated portfolio file in a single currency.",
                });
                ui.label(RichText::new("Start with the sample on the left. You can open your own scenario file once you know which model you want.").color(MUTED));
                return;
            }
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
                .selected_text(&result.layers[self.selected_detail].id)
                .show_ui(ui, |ui| {
                    for (index, layer) in result.layers.iter().enumerate() {
                        ui.selectable_value(&mut self.selected_detail, index, &layer.id);
                    }
                });
            let layer = &result.layers[self.selected_detail];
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

pub(crate) fn calibration_result(ui: &mut egui::Ui, report: &calibration::Report) {
    let unit = report.input.currency;
    ui.label(
        RichText::new(report.input.data_kind.to_string())
            .color(ACCENT)
            .strong(),
    );
    ui.heading("Price change from selling");
    ui.label(format!(
        "Asset {} · {} sales used to fit · {} later sales checked",
        report.input.asset_id, report.fit_events, report.check_events
    ));
    let rows = [
        ("Fit with less weight on outliers", &report.robust_fit),
        ("Ordinary fit (least squares)", &report.least_squares),
        ("No price impact", &report.no_impact),
    ];
    table(
        ui,
        "price-fit-measures",
        &[
            "Method",
            "Price drop per unit sold",
            "Average price error on later sales",
        ],
        rows.len(),
        |ui, index| {
            let (label, row) = rows[index];
            ui.label(label);
            ui.monospace(format!("{:.4} {unit}", row.price_impact));
            ui.monospace(format!("{:.4} {unit}", row.check_mean_absolute_error));
        },
    );
    ui.label(
        RichText::new(
            "Lower average error means the predicted prices were closer to the later sale prices.",
        )
        .small()
        .color(MUTED),
    );
    match report.check_for_scenario() {
        Ok(()) => {
            ui.colored_label(
                ACCENT,
                "Meets the check for use in a matching forced-sale scenario.",
            );
        }
        Err(error) => {
            ui.colored_label(ALERT, error.to_string());
        }
    }
    egui::CollapsingHeader::new("Training and verification details").show(ui, |ui| {
        ui.label(format!(
            "Fitted to sales known by {}",
            utc(report.input.fit_through)
        ));
        ui.label(format!(
            "Checked on later sales known by {}",
            utc(report.input.evaluate_through)
        ));
        ui.label(format!(
            "Earlier sales or revisions received after fitting {}",
            report.records_after_fit_receipt
        ));
        ui.label(format!(
            "Records received after the evaluation cutoff {}",
            report.records_after_evaluation_receipt
        ));
        ui.label(format!(
            "Largest sale used in fitting {} units",
            report.largest_fitted_sale
        ));
        ui.label(format!(
            "Outlier allowance {} {unit}",
            report.input.noise_allowance
        ));
        table(
            ui,
            "price-fit-training-measures",
            &[
                "Method",
                "Average price error on fitting sales",
                "Zero or negative prices in later check",
            ],
            rows.len(),
            |ui, index| {
                let (label, row) = rows[index];
                ui.label(label);
                ui.monospace(format!("{:.4} {unit}", row.fit_mean_absolute_error));
                ui.monospace(row.nonpositive_check_prices.to_string());
            },
        );
        ui.label("Reference price source");
        ui.label(&report.input.reference_source);
        ui.label("Fitting method and input checksum");
        ui.monospace(&report.method);
        ui.monospace(&report.input_sha256);
    });
}

fn funding_result(ui: &mut egui::Ui, run: &FundingRun, selected: &mut usize) {
    let (title, data_kind, unit, as_of, source) = match &run.inputs.driver {
        Driver::PriceShock {
            title,
            data_kind,
            unit,
            as_of,
            source,
            ..
        } => (title, data_kind, unit, as_of, source),
        Driver::ClearingShortfall { network, .. } => (
            &network.title,
            &network.data_kind,
            &network.unit,
            &network.as_of,
            &network.source,
        ),
    };
    ui.label(RichText::new(data_kind.to_string()).color(ACCENT).strong());
    ui.heading(title);
    if run.holders.len() > 1 {
        egui::ComboBox::from_id_salt("funding-holder")
            .selected_text(&run.holders[*selected].institution)
            .show_ui(ui, |ui| {
                for (index, holder) in run.holders.iter().enumerate() {
                    ui.selectable_value(selected, index, &holder.institution);
                }
            });
    } else {
        ui.label(&run.holders[*selected].institution);
    }
    let holder = &run.holders[*selected];
    let position = match &run.inputs.driver {
        Driver::PriceShock { position, .. } => position.as_ref(),
        Driver::ClearingShortfall { positions, .. } => &positions[*selected],
    };
    let settlement = &holder.with_margin_feedback;

    if let Some(shortfall) = holder.shortfall {
        ui.label(format!("Clearing shortfall {shortfall:.2} {unit}"));
    }
    ui.label(format!(
        "{} · initial price move {:+.4} {unit} per unit",
        holder.asset, holder.initial_price_change
    ));
    let (status, color) = match settlement.outcome {
        FundingOutcome::Equilibrium => ("Equilibrium", ACCENT),
        FundingOutcome::CapitalExhausted => ("Capital exhausted", ALERT),
        FundingOutcome::NonPositivePrice => ("Price reached zero or below", ALERT),
        FundingOutcome::IterationLimit => ("Iteration limit reached", ALERT),
    };
    ui.colored_label(
        color,
        format!("{status} · {} iterations", settlement.iterations),
    );
    if settlement.outcome == FundingOutcome::Equilibrium {
        ui.label(
            RichText::new(format!("Price {:.4} {unit} per unit", settlement.price))
                .size(24.0)
                .strong(),
        );
        ui.label(format!(
            "Retained {:.4} of {:.4} units · margin {:.2}%",
            settlement.retained_units,
            position.units,
            settlement.margin * 100.0
        ));
    }
    if let Some(amplification) = &holder.amplification {
        ui.label(format!("Price move amplified {:.5}×", amplification.total));
    }
    ui.add_space(6.0);
    egui::CollapsingHeader::new("Funding evidence").show(ui, |ui| {
        ui.label(format!(
            "Starting price {:.4} {unit} · capital {:.4} {unit} · margin {:.2}%",
            position.initial_price,
            position.capital,
            position.margin.initial * 100.0
        ));
        ui.label(format!(
            "Fixed-margin price {:.6} {unit} · {:?}",
            holder.fixed_margin.price, holder.fixed_margin.outcome
        ));
        ui.label(format!(
            "Last marked capital {:.6} {unit} · last price {:.6} {unit}",
            settlement.capital, settlement.price
        ));
        ui.label(format!(
            "Fixed-point residuals {:.3e} units and {:.3e} {unit} per unit",
            settlement.position_residual, settlement.price_residual
        ));
        if let Some(amplification) = &holder.amplification {
            ui.label(format!(
                "Baseline {:.5}× · loss contribution {:+.5}× · margin contribution {:+.5}×",
                amplification.baseline,
                amplification.loss_component,
                amplification.margin_component
            ));
        }
        if let Some(limit) = holder.small_shock_impact_limit {
            ui.label(format!(
                "Constant-margin small-shock impact limit {limit:.6}"
            ));
        } else {
            ui.label("Constant-margin small-shock impact limit is unbounded");
        }
    });
    egui::CollapsingHeader::new("Inputs and solver").show(ui, |ui| {
        ui.label(source);
        ui.label(format!("Declared as-of time {}", utc(*as_of)));
        ui.label(&run.solver_version);
        ui.label(format!(
            "Tolerance {:.3e} · cap {}",
            run.settings.tolerance, run.settings.max_iterations
        ));
        ui.label("Input SHA-256");
        ui.monospace(&run.input_digest);
    });
}

fn balance_sheet_result(ui: &mut egui::Ui, run: &RegulatoryRun, selected: &mut usize) {
    let input = &run.inputs;
    ui.label(
        RichText::new(input.data_kind.to_string())
            .color(ACCENT)
            .strong(),
    );
    ui.heading(&input.title);
    ui.label(RichText::new(input.rule_edition.label()).color(MUTED));
    if run.results.len() > 1 {
        egui::ComboBox::from_id_salt("balance-sheet-institution")
            .selected_text(&run.results[*selected].institution)
            .show_ui(ui, |ui| {
                for (index, row) in run.results.iter().enumerate() {
                    ui.selectable_value(selected, index, &row.institution);
                }
            });
    } else {
        ui.label(&run.results[*selected].institution);
    }
    let row = &run.results[*selected];
    ui.label(
        RichText::new(format!(
            "Total applied loss {:.2} {}",
            row.total_applied_loss, input.unit
        ))
        .size(24.0)
        .strong(),
    );
    if row.capital_exhausted {
        ui.colored_label(ALERT, "Tier 1 capital exhausted");
    }
    let metrics = [
        ("Liquidity coverage", &row.before.lcr, &row.after.lcr),
        ("Net stable funding", &row.before.nsfr, &row.after.nsfr),
        ("Leverage", &row.before.leverage, &row.after.leverage),
    ];
    table(
        ui,
        "balance-sheet-ratios",
        &["Ratio", "Before", "After", "Threshold", "After stress"],
        metrics.len(),
        |ui, i| {
            let (name, before, after) = metrics[i];
            ui.label(name);
            regulatory_ratio(ui, before);
            regulatory_ratio(ui, after);
            ui.monospace(format!("{:.0}%", after.threshold * 100.0));
            let state = match after.status {
                Threshold::BelowThreshold => "Below threshold",
                Threshold::MeetsThreshold => "Meets threshold",
                Threshold::Unavailable => "Denominator is zero",
            };
            ui.label(state);
        },
    );
    egui::CollapsingHeader::new("Loss and ratio evidence").show(ui, |ui| {
        if let Some(loss) = row.creditor_loss {
            ui.label(format!("Creditor loss {loss:.2} {}", input.unit));
        } else if run.clearing.is_some() {
            ui.label("Creditor loss unavailable for this institution");
        }
        if let Some(loss) = row.price_loss {
            ui.label(format!("Price loss {loss:.2} {}", input.unit));
        }
        ui.label(format!(
            "Loss beyond liquid assets {:.2} {}",
            row.loss_beyond_hqla, input.unit
        ));
        ui.label(format!(
            "HQLA after caps {:.2} {} · 30-day net outflows {:.2} {}",
            row.after.lcr.numerator, input.unit, row.after.lcr.denominator, input.unit
        ));
        ui.label(format!(
            "Required stable funding {:.2} {} · leverage exposure {:.2} {}",
            row.after.nsfr.denominator, input.unit, row.after.leverage.denominator, input.unit
        ));
    });
    egui::CollapsingHeader::new("Inputs and solver").show(ui, |ui| {
        ui.label(&input.source);
        ui.label(format!("Declared as-of time {}", utc(input.as_of)));
        ui.label(&run.solver_version);
        ui.label("Input SHA-256");
        ui.monospace(&run.input_digest);
    });
}

fn regulatory_ratio(ui: &mut egui::Ui, ratio: &Ratio) {
    let color = match ratio.status {
        Threshold::BelowThreshold => ALERT,
        Threshold::MeetsThreshold => ACCENT,
        Threshold::Unavailable => MUTED,
    };
    let formatted = ratio
        .value
        .map(|value| format!("{:.2}%", value * 100.0))
        .unwrap_or_else(|| "Unavailable".to_owned());
    ui.label(RichText::new(formatted).monospace().color(color));
}

pub(crate) fn amount(ui: &mut egui::Ui, value: f64) {
    ui.monospace(format!("{value:.2}"))
        .on_hover_text(value.to_string());
}

pub(crate) fn table(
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

fn fire_sale_result(ui: &mut egui::Ui, run: &FireSaleRun, selected_asset: &mut usize) {
    let input = &run.inputs.network;
    ui.label(
        RichText::new(input.data_kind.to_string())
            .color(ACCENT)
            .strong(),
    );
    ui.heading(&input.title);
    match &run.coupled.outcome {
        Outcome::Converged => {
            ui.colored_label(
                ACCENT,
                format!("Converged in {} rounds", run.coupled.rounds.len()),
            );
        }
        Outcome::RoundLimit => {
            ui.colored_label(ALERT, "The round limit was reached.");
        }
        Outcome::PriceFloor { asset, round } => {
            ui.colored_label(
                ALERT,
                format!("{asset} reached the price floor in round {round}."),
            );
        }
        Outcome::UnsettledClearing { round } => {
            ui.colored_label(ALERT, format!("Clearing did not settle in round {round}."));
        }
    }
    if let Some(terminal) = &run.coupled.terminal {
        ui.label(
            RichText::new(format!(
                "Shortfall {:.2} {}",
                terminal.clearing.total_shortfall, input.unit
            ))
            .size(27.0)
            .strong(),
        );
    }
    if let Some(terminal) = &run.zero_impact.terminal {
        ui.label(format!(
            "Zero-impact shortfall {:.2} {}",
            terminal.clearing.total_shortfall, input.unit
        ));
    }
    if let Some(feedback) = &run.feedback {
        ui.label(format!(
            "Additional shortfall from price impact {:.2} {}",
            feedback.added_shortfall, input.unit
        ));
        if !feedback.additional_defaults.is_empty() {
            ui.colored_label(
                ALERT,
                format!(
                    "Additional defaults {}",
                    feedback.additional_defaults.join(", ")
                ),
            );
        }
    }
    ui.add_space(8.0);
    egui::CollapsingHeader::new("Round evidence")
        .default_open(true)
        .show(ui, |ui| {
            egui::ComboBox::from_id_salt("round-asset")
                .selected_text(&run.inputs.assets[*selected_asset].id)
                .show_ui(ui, |ui| {
                    for (index, asset) in run.inputs.assets.iter().enumerate() {
                        ui.selectable_value(selected_asset, index, &asset.id);
                    }
                });
            table(
                ui,
                "fire-sale-path",
                &[
                    "Round",
                    "Price",
                    "Next price",
                    "Units sold",
                    "Total shortfall",
                ],
                run.coupled.rounds.len(),
                |ui, i| {
                    let round = &run.coupled.rounds[i];
                    ui.monospace(round.number.to_string());
                    amount(ui, round.prices[*selected_asset]);
                    amount(ui, round.next_prices[*selected_asset]);
                    amount(
                        ui,
                        round
                            .sold_units
                            .iter()
                            .map(|held| held[*selected_asset])
                            .sum(),
                    );
                    amount(ui, round.shortfall.iter().sum());
                },
            );
        });
    egui::CollapsingHeader::new("Fire-sale inputs and solver").show(ui, |ui| {
        ui.label(&input.source);
        ui.label(format!("Declared as-of time {}", utc(input.as_of)));
        ui.label(&run.solver_version);
        ui.label(format!(
            "Tolerance {:.3e} · round cap {}",
            run.settings.tolerance, run.settings.max_rounds
        ));
        ui.label("Input SHA-256");
        ui.monospace(&run.input_digest);
    });
}

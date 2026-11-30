use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use beacon_core::liquidity::{ExclusionReason, Market, MarketResult, Report, Selection, Session};
use chrono::NaiveDate;
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, primary_button};
use crate::{desktop_network, liquidity};

type Progress = Arc<Mutex<Option<(usize, usize, String)>>>;

pub(crate) struct Panel {
    from: String,
    through: String,
    us: bool,
    euro_area: bool,
    day: String,
    report: Option<Arc<Report>>,
    pub(crate) progress: Progress,
}

pub(crate) enum Action {
    Collect(Selection),
    Open(PathBuf),
    Export(Arc<Report>, PathBuf),
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            from: "2018-04-03".into(),
            through: liquidity::yesterday().to_string(),
            us: true,
            euro_area: true,
            day: String::new(),
            report: None,
            progress: Arc::default(),
        }
    }
}

fn name(market: Market) -> &'static str {
    match market {
        Market::Us => "United States",
        Market::EuroArea => "Euro area",
    }
}

fn position(market: Market) -> [f32; 2] {
    match market {
        Market::Us => [-99.0, 40.0],
        Market::EuroArea => [11.0, 49.0],
    }
}

fn day(market: &MarketResult, date: NaiveDate) -> Option<&Session> {
    market
        .sessions
        .binary_search_by_key(&date, |session| session.day)
        .ok()
        .map(|index| &market.sessions[index])
}

impl Panel {
    pub(crate) fn show_report(&mut self, report: Arc<Report>) {
        self.day = report
            .markets
            .iter()
            .filter_map(|market| market.sessions.last().map(|session| session.day))
            .max()
            .unwrap_or(report.input.selection.through)
            .to_string();
        self.report = Some(report);
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Funding data");
        ui.checkbox(&mut self.us, "United States");
        ui.checkbox(&mut self.euro_area, "Euro area");
        ui.add_space(7.0);
        ui.label("Collect from");
        ui.add(egui::TextEdit::singleline(&mut self.from).hint_text("YYYY-MM-DD"));
        ui.label("Collect through");
        ui.add(egui::TextEdit::singleline(&mut self.through).hint_text("YYYY-MM-DD"));
        ui.label(
            RichText::new("Allow about 16 months of earlier data to score a day.")
                .small()
                .color(MUTED),
        );
        ui.add_space(5.0);
        let selection = self.selection();
        if ui
            .add_enabled(selection.is_some(), primary_button("Collect and train"))
            .clicked()
            && let Some(selection) = selection
        {
            return Some(Action::Collect(selection));
        }
        if ui.button("Open saved report…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Funding report (JSON)", &["json"])
                .pick_file()
        {
            return Some(Action::Open(path));
        }
        if let Ok(progress) = self.progress.lock()
            && let Some((done, total, label)) = progress.as_ref()
        {
            ui.add(
                egui::ProgressBar::new(*done as f32 / *total as f32)
                    .text(format!("{done} of {total} batches")),
            );
            ui.label(label);
        }
        None
    }

    fn selection(&self) -> Option<Selection> {
        let from: NaiveDate = self.from.trim().parse().ok()?;
        let through: NaiveDate = self.through.trim().parse().ok()?;
        let markets = [
            self.us.then_some(Market::Us),
            self.euro_area.then_some(Market::EuroArea),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        (through >= from && through <= liquidity::yesterday() && !markets.is_empty()).then_some(
            Selection {
                from,
                through,
                markets,
            },
        )
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Liquidity stress");
        ui.label("Find unusual borrowing costs and trading activity in wholesale funding markets.");
        let Some(report) = &self.report else {
            ui.add_space(12.0);
            ui.label("Choose markets and a date range. BEACON collects official data from the New York Fed and the European Central Bank, then fits the model on this Mac.");
            ui.label("Open a saved report to inspect results offline.");
            return None;
        };
        ui.add_space(9.0);
        if ui.button("Export replayable report…").clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("Funding report (JSON)", &["json"])
                .set_file_name("BEACON-liquidity-stress.json")
                .save_file()
        {
            return Some(Action::Export(Arc::clone(report), path));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Market date");
            ui.add(
                egui::TextEdit::singleline(&mut self.day)
                    .desired_width(112.0)
                    .hint_text("YYYY-MM-DD"),
            );
            if ui.button("Latest scored date").clicked()
                && let Some(latest) = report
                    .markets
                    .iter()
                    .filter_map(|market| market.sessions.last())
                    .map(|session| session.day)
                    .max()
            {
                self.day = latest.to_string();
            }
        });
        if let Ok(date) = self.day.trim().parse::<NaiveDate>() {
            desktop_network::funding_map(
                ui,
                report.markets.iter().map(|market| {
                    (
                        name(market.market),
                        position(market.market),
                        day(market, date).map(|session| session.alert),
                    )
                }),
            );
            ui.label(
                RichText::new("Red · Unusual     Green · Within range     Outline · No score")
                    .small()
                    .color(MUTED),
            );
            for market in &report.markets {
                ui.group(|ui| market_result(ui, market, date));
            }
        } else {
            ui.colored_label(MUTED, "Enter a trading date in YYYY-MM-DD format.");
        }
        ui.add_space(9.0);
        ui.heading("Historical checks");
        ui.label(
            "Scored dates around documented stress and a comparison period outside those episodes.",
        );
        for episode in &report.episodes {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} · {}", episode.name, name(episode.market)));
                if episode.sessions > 0 {
                    if ui
                        .button(format!(
                            "{} of {} flagged",
                            episode.alerts, episode.sessions
                        ))
                        .clicked()
                    {
                        let market = report
                            .markets
                            .iter()
                            .find(|market| market.market == episode.market);
                        if let Some(date) = episode.first_alert.or_else(|| {
                            market.and_then(|market| {
                                market
                                    .sessions
                                    .iter()
                                    .find(|session| {
                                        (episode.from..=episode.through).contains(&session.day)
                                    })
                                    .map(|session| session.day)
                            })
                        }) {
                            self.day = date.to_string();
                        }
                    }
                } else {
                    ui.label("No sessions scored");
                }
                if let Some(source) = &episode.source {
                    ui.hyperlink_to("Published review", source);
                }
            });
        }
        egui::CollapsingHeader::new("Training, data coverage and checksums").show(ui, |ui| {
            ui.label("The model learns from 252 earlier sessions and uses another 60 earlier sessions to set the alert level. Historical data can include later revisions.");
            ui.monospace(&report.recipe);
            ui.label("Input SHA-256");
            ui.monospace(&report.input_sha256);
            for market in &report.markets {
                ui.label(format!("{} · {} source fields · {} unavailable fields · {} excluded dates · {} scored", name(market.market),
                    market.source_fields, market.withheld_fields, market.excluded.len(), market.sessions.len()));
            }
            ui.label("The exported report includes every fitting window, source receipt and the interest-rate spread comparison.");
        });
        None
    }
}

fn market_result(ui: &mut egui::Ui, market: &MarketResult, date: NaiveDate) {
    ui.strong(name(market.market));
    let Some(session) = day(market, date) else {
        let reason = market.excluded.binary_search_by_key(&date, |exclusion| exclusion.day).ok()
            .map(|index| match market.excluded[index].reason {
                ExclusionReason::Missing => "Required observations missing.",
                ExclusionReason::Contingency => "ECB contingency calculation.",
                ExclusionReason::UnorderedRates => "Rate percentiles out of order.",
            }).unwrap_or("This date has no score. It may be before the fitting period or outside the reported trading dates.");
        ui.colored_label(MUTED, reason);
        return;
    };
    ui.colored_label(
        if session.alert { ALERT } else { ACCENT },
        if session.alert {
            "Unusual"
        } else {
            "Within range"
        },
    );
    if session.quarter_end {
        ui.label(
            RichText::new("Near quarter-end. Reporting dates can affect funding activity.")
                .small()
                .color(MUTED),
        );
    }
    let fit = &market.fits[session.fit];
    let mut order: Vec<_> = (0..market.features.len()).collect();
    order.sort_unstable_by(|&left, &right| {
        session.deviations[right]
            .abs()
            .total_cmp(&session.deviations[left].abs())
    });
    for &index in order.iter().take(3) {
        let feature = &market.features[index];
        ui.label(format!(
            "{} · {:.2} {}",
            feature.label, session.values[index], feature.unit
        ));
    }
    egui::CollapsingHeader::new("All signals and alert level")
        .id_salt(market.market as usize)
        .show(ui, |ui| {
            ui.label(format!(
                "Score {:.4} · Alert above {:.4}",
                session.score, fit.threshold
            ));
            ui.label(format!(
                "Training {} to {} · Setting alert level {} to {}",
                fit.training_from,
                fit.training_through,
                fit.calibration_from,
                fit.calibration_through
            ));
            for index in order {
                let feature = &market.features[index];
                ui.label(format!(
                    "{} · {:.2} {}",
                    feature.label, session.values[index], feature.unit
                ));
            }
        });
}

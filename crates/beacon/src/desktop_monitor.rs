use beacon_core::Unit;
use beacon_core::monitoring::{Direction, Feed, Freshness, Health, Threshold, View};
use chrono::{DateTime, Utc};
use eframe::egui::{self, Color32, RichText};

use crate::desktop::{ACCENT, ALERT, INK, MUTED, utc};

pub enum Action {
    Inspect(String),
    Refresh(Option<Feed>),
    ChangeThreshold(Feed, Option<Threshold>),
    ChangeSchedule(Feed, Option<u16>),
}

#[derive(Default)]
pub struct Panel {
    views: Vec<View>,
    cutoff: String,
    search: String,
    rules: [ThresholdEdit; Feed::ALL.len()],
    input_error: Option<&'static str>,
}

struct ThresholdEdit {
    direction: Direction,
    amount: String,
}

impl Default for ThresholdEdit {
    fn default() -> Self {
        Self {
            direction: Direction::AtOrAbove,
            amount: String::new(),
        }
    }
}

impl Panel {
    pub fn cutoff_text(&self) -> String {
        self.cutoff.clone()
    }

    pub fn update(&mut self, views: Vec<View>) {
        for (index, (edit, view)) in self.rules.iter_mut().zip(&views).enumerate() {
            if self
                .views
                .get(index)
                .is_some_and(|previous| previous.threshold == view.threshold)
            {
                continue;
            }
            *edit = view
                .threshold
                .map_or_else(ThresholdEdit::default, |rule| ThresholdEdit {
                    direction: rule.direction,
                    amount: rule.amount.to_string(),
                });
        }
        self.views = views;
    }

    pub(crate) fn next_refresh(&self) -> Option<(Feed, DateTime<Utc>)> {
        Feed::ALL
            .into_iter()
            .zip(&self.views)
            .filter(|(feed, _)| feed.supports_refresh())
            .filter_map(|(feed, view)| view.schedule.map(|schedule| (feed, schedule.eligible_at)))
            .min_by_key(|(_, eligible)| *eligible)
    }

    pub(crate) fn background_cutoff(&self) -> DateTime<Utc> {
        if self.cutoff.trim().is_empty() {
            Utc::now()
        } else {
            self.views.first().map_or_else(Utc::now, |view| view.cutoff)
        }
    }

    pub fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label(RichText::new("Data sources").size(18.0).strong());
        ui.add_space(9.0);
        let refresh = egui::Button::new(
            RichText::new("Refresh sources")
                .strong()
                .color(Color32::WHITE),
        )
        .fill(ACCENT);
        if ui.add(refresh).clicked() {
            self.cutoff.clear();
            return Some(Action::Refresh(None));
        }
        ui.label(
            RichText::new("Refresh connects to the listed providers.")
                .small()
                .color(MUTED),
        );
        ui.add_space(12.0);
        ui.separator();
        let date_label = ui.label(RichText::new("What was known by").strong());
        let cutoff = ui
            .add(
                egui::TextEdit::singleline(&mut self.cutoff)
                    .desired_width(f32::INFINITY)
                    .hint_text("Now or YYYY-MM-DD"),
            )
            .labelled_by(date_label.id);
        ui.label(
            RichText::new("Leave blank for now, or enter a date in UTC.")
                .small()
                .color(MUTED),
        );
        if ui.button("View as of").clicked()
            || (cutoff.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            return Some(Action::Inspect(self.cutoff.clone()));
        }
        None
    }

    pub fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Rates and indicators");
        ui.label(RichText::new("Refresh to check for new values. Open a source’s details to see when it was received or set an alert.").color(MUTED));
        if let Some(view) = self.views.first() {
            ui.label(
                RichText::new(format!(
                    "As of {} UTC",
                    view.cutoff.format("%d %b %Y, %H:%M")
                ))
                .color(MUTED),
            );
        }
        if let Some(message) = self.input_error {
            ui.colored_label(ALERT, message);
        }
        ui.add_space(9.0);
        let filter = ui.label("Find a rate or indicator");
        ui.add(
            egui::TextEdit::singleline(&mut self.search)
                .desired_width(310.0)
                .hint_text("Name, provider, or series code"),
        )
        .labelled_by(filter.id);
        let search = self.search.trim().to_lowercase();

        let mut action = None;
        let mut visible = 0;
        for ((feed, view), edit) in Feed::ALL.into_iter().zip(&self.views).zip(&mut self.rules) {
            if !search.is_empty() {
                let contract = view.contract;
                let description = format!(
                    "{} {} {} {}",
                    view.display_title, contract.provider, contract.series_key, contract.id
                )
                .to_lowercase();
                if !search
                    .split_whitespace()
                    .all(|word| description.contains(word))
                {
                    continue;
                }
            }
            visible += 1;
            if let Some(result) = series_card(ui, feed, view, edit) {
                match result {
                    Ok(Action::Refresh(Some(feed))) => {
                        self.cutoff.clear();
                        action = Some(Action::Refresh(Some(feed)));
                    }
                    Ok(action_value) => action = Some(action_value),
                    Err(message) => self.input_error = Some(message),
                }
            }
            ui.add_space(7.0);
        }
        if visible == 0 && !search.is_empty() {
            ui.label("No matching series. Try a shorter name or another code.");
        }
        if action.is_some() {
            self.input_error = None;
        }
        action
    }

    pub(crate) fn alert_history(&self, ui: &mut egui::Ui) {
        ui.heading("Alert history");
        ui.label(
            RichText::new(
                "Alerts are recorded when a fresh, verified value first reaches a threshold.",
            )
            .color(MUTED),
        );
        if let Some(view) = self.views.first() {
            ui.label(RichText::new(format!("Recorded by {}", utc(view.cutoff))).color(MUTED));
        }
        let mut alerts: Vec<_> = self
            .views
            .iter()
            .flat_map(|view| view.alerts.iter().map(move |alert| (view.contract, alert)))
            .collect();
        if alerts.is_empty() {
            ui.label("No alerts were recorded by this date. Set a threshold in the series details to start.");
            return;
        }
        alerts.sort_unstable_by(|(a_contract, a), (b_contract, b)| {
            (b.raised_at, b_contract.id).cmp(&(a.raised_at, a_contract.id))
        });
        if alerts.len() > 100 {
            ui.label(format!(
                "Showing the latest 100 of {} alerts.",
                alerts.len()
            ));
        }
        for (index, (contract, alert)) in alerts.into_iter().take(100).enumerate() {
            ui.push_id(index, |ui| {
                crate::desktop::panel(Color32::WHITE).show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(RichText::new(contract.title).size(17.0).strong());
                    let unit = display_unit(contract.unit);
                    ui.label(format!(
                        "{} {} reached the threshold of {} {} ({})",
                        alert.value,
                        unit,
                        alert.rule.amount,
                        unit,
                        direction_label(alert.rule.direction).to_lowercase(),
                    ));
                    ui.label(
                        RichText::new(format!(
                            "Recorded {} · Observation {} · Revision {}",
                            utc(alert.raised_at),
                            alert.period,
                            alert.revision,
                        ))
                        .small()
                        .color(MUTED),
                    );
                    egui::CollapsingHeader::new("Response checksum").show(ui, |ui| {
                        ui.monospace(&alert.response_sha256);
                    });
                });
            });
            ui.add_space(6.0);
        }
    }
}

fn series_card(
    ui: &mut egui::Ui,
    feed: Feed,
    view: &View,
    edit: &mut ThresholdEdit,
) -> Option<Result<Action, &'static str>> {
    let mut action = None;
    egui::Frame::new().fill(Color32::WHITE)
        .stroke(egui::Stroke::new(1.0, Color32::from_rgb(218, 225, 221)))
        .corner_radius(8).inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(view.display_title).size(20.0).strong());
                ui.label(RichText::new(view.contract.provider).small().color(MUTED));
            });
            let measure_note = match feed {
                Feed::FredRrp => Some("Saved records from the earlier FRED connection. Choose Overnight reverse repos for fresh data."),
                Feed::NyFedOvernightRrp => Some("Accepted cash in overnight Treasury reverse repos, totaled by operation date."),
                Feed::BlsCpi => Some("1982–84 = 100 · Before seasonal adjustment"),
                Feed::CftcTreasuryNetShort => Some("Positive values mean more short than long contracts. Dates show when positions were measured."),
                Feed::ImfUsHouseholdDebt => Some("Annual household debt across all instruments, as a share of GDP."),
                _ => feed.measure_description(),
            };
            if let Some(note) = measure_note {
                ui.label(RichText::new(note).small().color(MUTED));
            }
            let latest = view.observations.iter().rev().find_map(|record| {
                let observation = &record.observation;
                observation.value.map(|value| (observation.period, value))
            });
            if let Some((period, value)) = latest {
                let decimals = match view.contract.unit {
                    Unit::PercentOfGdp | Unit::PercentagePoints => 2,
                    Unit::Contracts => 0,
                    _ => 3,
                };
                let (condition, color) = match view.freshness {
                    Freshness::Fresh => ("Fresh", ACCENT),
                    Freshness::Stale => ("Stale", ALERT),
                    Freshness::Unavailable => ("Unavailable", MUTED),
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("{value:.decimals$} {}", display_unit(view.contract.unit))).size(25.0).strong().color(INK))
                        .on_hover_text(format!("{value} {}", display_unit(view.contract.unit)));
                    ui.label(RichText::new(period.format("%d %b %Y").to_string()).color(MUTED));
                    ui.colored_label(color, condition);
                });
                trend(ui, view);
            } else {
                ui.label("No verified observations at this cutoff.");
            }
            if feed.supports_refresh() && let Some(check) = &view.latest_refresh {
                match check.health {
                    Health::Available => {}
                    Health::CredentialsRequired | Health::Unavailable | Health::Rejected => {
                        ui.label(RichText::new(&check.detail).color(ALERT));
                    }
                };
            }
            if view.threshold_met == Some(true) {
                ui.colored_label(ALERT, "Local threshold reached");
            }

            let details_label = match feed {
                Feed::FredRrp => "Saved FRED details",
                Feed::EcbEstr => "€STR details",
                Feed::BisCreditRatio => "Credit ratio details",
                Feed::BisCreditGap => "Credit gap details",
                Feed::NyFedSofr => "SOFR details",
                Feed::NyFedSofr99 => "SOFR percentile details",
                Feed::NyFedEffr => "Federal funds rate details",
                Feed::NyFedObfr => "Bank funding rate details",
                Feed::BoeBankRate => "UK policy rate details",
                Feed::BoeSonia => "UK overnight rate details",
                Feed::BlsCpi => "Consumer price index details",
                Feed::FdicChaseDeposits => "Domestic deposit details",
                Feed::WorldBankUsBankCredit => "Bank credit details",
                Feed::CftcTreasuryNetShort => "Treasury futures details",
                Feed::ImfUsHouseholdDebt => "Household debt details",
                Feed::NyFedOvernightRrp => "Reverse repo details",
                Feed::EcbBankLcr => "Liquidity coverage details",
                Feed::EcbBankCet1 => "Core capital details",
                Feed::EcbBankNpl => "Problem loans details",
                Feed::OfrDvpOvernight | Feed::OfrDvpOvernightFinal => "Overnight and open repo details",
                Feed::OfrDvpOver30 | Feed::OfrDvpOver30Final => "Longer-term repo details",
            };
            egui::CollapsingHeader::new(details_label)
                .id_salt(view.contract.id)
                .show(ui, |ui| {
                    details(ui, view);
                    if feed == Feed::NyFedOvernightRrp && let Some((period, _)) = latest {
                        ui.hyperlink_to(
                            format!("© {} Federal Reserve Bank of New York. Content from the New York Fed subject to the Terms of Use at newyorkfed.org.", period.format("%Y")),
                            view.contract.terms_url,
                        );
                    }
                    if !feed.supports_refresh() {
                        return;
                    }
                    if ui.button("Refresh this series").clicked() {
                        action = Some(Ok(Action::Refresh(Some(feed))));
                    }
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Local threshold");
                        egui::ComboBox::from_id_salt((view.contract.id, "threshold"))
                            .selected_text(direction_label(edit.direction))
                            .show_ui(ui, |ui| {
                                for direction in [Direction::AtOrAbove, Direction::AtOrBelow] {
                                    ui.selectable_value(&mut edit.direction, direction, direction_label(direction));
                                }
                            });
                        ui.add(egui::TextEdit::singleline(&mut edit.amount).desired_width(74.0).hint_text("Value"));
                        ui.label(display_unit(view.contract.unit));
                        if ui.button("Set alert").clicked() {
                            action = Some(edit.amount.trim().parse::<f64>()
                                .map(|amount| Action::ChangeThreshold(feed, Some(Threshold { direction: edit.direction, amount })))
                                .map_err(|_| "Enter a numeric threshold in the series unit."));
                        }
                        if ui.add_enabled(view.threshold.is_some(), egui::Button::new("Remove")).clicked() {
                            action = Some(Ok(Action::ChangeThreshold(feed, None)));
                        }
                    });
                    ui.add_space(8.0);
                    if let Some(change) = schedule_controls(ui, view) {
                        action = Some(Ok(Action::ChangeSchedule(feed, change)));
                    }
                });
        });
    action
}

fn schedule_controls(ui: &mut egui::Ui, view: &View) -> Option<Option<u16>> {
    let current = view.schedule.map(|schedule| schedule.every_hours);
    let mut selected = current;
    ui.horizontal_wrapped(|ui| {
        let label = ui.label("Automatic refresh");
        egui::ComboBox::from_id_salt((view.contract.id, "refresh-schedule"))
            .selected_text(schedule_label(selected))
            .show_ui(ui, |ui| {
                for hours in [None, Some(1), Some(6), Some(12), Some(24), Some(168)] {
                    ui.selectable_value(&mut selected, hours, schedule_label(hours));
                }
            })
            .response
            .labelled_by(label.id);
        ui.label(
            RichText::new("While this workspace is open")
                .small()
                .color(MUTED),
        );
    });
    if let Some(schedule) = view.schedule {
        ui.label(
            RichText::new(format!("Next check {}", utc(schedule.eligible_at)))
                .small()
                .color(MUTED),
        );
    }
    (selected != current).then_some(selected)
}

fn schedule_label(hours: Option<u16>) -> String {
    match hours {
        None => "Off".to_owned(),
        Some(1) => "Every hour".to_owned(),
        Some(168) => "Every week".to_owned(),
        Some(hours) => format!("Every {hours} hours"),
    }
}

fn direction_label(direction: Direction) -> &'static str {
    match direction {
        Direction::AtOrAbove => "At or above",
        Direction::AtOrBelow => "At or below",
    }
}

fn display_unit(unit: Unit) -> &'static str {
    match unit {
        Unit::Percent => "%",
        Unit::PercentOfGdp => "% of GDP",
        Unit::PercentagePoints => "pp",
        Unit::UsdBillions => "USD bn",
        Unit::Index1982To1984 => "index points",
        other => other.as_str(),
    }
}

fn details(ui: &mut egui::Ui, view: &View) {
    let contract = view.contract;
    ui.label(contract.citation);
    ui.monospace(contract.series_key);
    ui.label(format!(
        "Freshness window {} calendar days",
        contract.fresh_days
    ));
    let missing = view
        .observations
        .iter()
        .filter(|row| row.observation.value.is_none())
        .count();
    ui.label(format!(
        "{} reported periods · {missing} recorded without a value",
        view.observations.len()
    ));
    if let Some(check) = &view.latest_refresh {
        ui.label(format!("Last refresh attempt {}", utc(check.finished_at)));
    }
    if let Some(digest) = &view.input_digest {
        ui.label(format!("Certificate {}", view.policy_version));
        ui.monospace(digest);
    }
    ui.label(format!("Exact cutoff {}", utc(view.cutoff)));
    ui.horizontal_wrapped(|ui| {
        ui.hyperlink_to("Provider series", contract.source_url);
        ui.hyperlink_to("Provider terms", contract.terms_url);
    });
    provider_checks(ui, view);
    egui::ScrollArea::both()
        .id_salt((contract.id, "history"))
        .max_height(188.0)
        .show_rows(ui, 19.0, view.observations.len() + 1, |ui, range| {
            egui::Grid::new((contract.id, "observations"))
                .striped(true)
                .show(ui, |ui| {
                    for index in range {
                        if index == 0 {
                            for name in [
                                "Period",
                                "Value",
                                "Rev.",
                                "Published",
                                "First seen (UTC)",
                                "Certified (UTC)",
                            ] {
                                ui.label(RichText::new(name).small().strong());
                            }
                        } else {
                            let row = &view.observations[view.observations.len() - index];
                            let observation = &row.observation;
                            ui.monospace(observation.period.to_string());
                            ui.label(observation.value.map_or_else(
                                || "Unavailable".to_owned(),
                                |value| value.to_string(),
                            ));
                            ui.monospace(observation.revision.to_string());
                            ui.label(
                                observation
                                    .published_at
                                    .map_or_else(|| "Unknown".to_owned(), utc),
                            );
                            ui.monospace(utc(row.first_seen_at));
                            ui.monospace(utc(row.certified_at));
                        }
                        ui.end_row();
                    }
                });
        });
}

fn provider_checks(ui: &mut egui::Ui, view: &View) {
    if view.provider_checks.is_empty() {
        return;
    }
    egui::CollapsingHeader::new(format!("Provider checks ({})", view.provider_checks.len()))
        .id_salt((view.contract.id, "provider-checks"))
        .show(ui, |ui| {
            for check in view.provider_checks.iter().rev().take(8) {
                let refresh = &check.refresh;
                let (outcome, color) = match refresh.health {
                    Health::Available => ("Verified", ACCENT),
                    Health::CredentialsRequired => ("Credentials required", ALERT),
                    Health::Unavailable => ("Unavailable", ALERT),
                    Health::Rejected => ("Rejected", ALERT),
                };
                ui.group(|ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.colored_label(color, outcome);
                        ui.label(utc(refresh.finished_at));
                    });
                    ui.label(&refresh.detail);
                    if let Some(window) = check.request_window {
                        ui.label(format!("Checked {} to {}", window.from, window.through));
                    }
                    if let Some(receipt) = &check.receipt {
                        ui.label(format!(
                            "{} reported periods · {} without values",
                            receipt.represented_periods, receipt.blank_periods
                        ));
                        egui::CollapsingHeader::new("Response evidence")
                            .id_salt(refresh.started_at)
                            .show(ui, |ui| {
                                ui.label(format!("Started {}", utc(refresh.started_at)));
                                ui.label(format!("Received {}", utc(receipt.received_at)));
                                if let Some(at) = receipt.hosted_retrieved_at {
                                    ui.label(format!("Hosted copy retrieved {}", utc(at)));
                                }
                                ui.label("Response SHA-256");
                                ui.monospace(&receipt.response_sha256);
                                if let Some(digest) = &receipt.metadata_sha256 {
                                    ui.label("Metadata SHA-256");
                                    ui.monospace(digest);
                                }
                            });
                    }
                });
            }
            if view.provider_checks.len() > 8 {
                ui.label("Showing the latest eight checks by this cutoff.");
            }
        });
}

fn trend(ui: &mut egui::Ui, view: &View) {
    let rows = &view.observations[view.observations.len().saturating_sub(24)..];
    let (Some(first), Some(last)) = (rows.first(), rows.last()) else {
        return;
    };
    let days = (last.observation.period - first.observation.period).num_days();
    let min = rows
        .iter()
        .filter_map(|r| r.observation.value)
        .fold(f64::INFINITY, f64::min);
    let max = rows
        .iter()
        .filter_map(|r| r.observation.value)
        .fold(f64::NEG_INFINITY, f64::max);
    let scale = max - min;
    if days == 0 || !scale.is_finite() {
        return;
    }
    let (bounds, _) = ui.allocate_exact_size(
        egui::vec2(ui.available_width().min(360.0), 22.0),
        egui::Sense::hover(),
    );
    let bounds = bounds.shrink(2.0);
    let mut previous = None;
    for record in rows {
        let observation = &record.observation;
        let point = observation.value.map(|value| {
            let x = (observation.period - first.observation.period).num_days() as f32 / days as f32;
            let y = if scale == 0.0 {
                0.5
            } else {
                ((value - min) / scale) as f32
            };
            egui::pos2(
                bounds.left() + x * bounds.width(),
                bounds.bottom() - y * bounds.height(),
            )
        });
        if let (Some(start), Some(end)) = (previous, point) {
            ui.painter()
                .line_segment([start, end], egui::Stroke::new(1.4, ACCENT));
        }
        if let Some(dot) = point {
            ui.painter().circle_filled(dot, 1.3, ACCENT);
        }
        previous = point;
    }
}

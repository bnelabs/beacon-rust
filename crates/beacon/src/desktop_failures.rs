use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use beacon_core::failures::{self, Failure, Identity, View};
use chrono::{Datelike, NaiveDate};
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, MUTED, primary_button};

pub(crate) enum Action {
    Read(String),
    Refresh,
    Import(PathBuf, PathBuf),
    Export(Box<View>, PathBuf, bool),
}

#[derive(Default)]
pub(crate) struct Panel {
    cutoff: String,
    view: Option<View>,
    years: Vec<i32>,
    states: Vec<String>,
    year: Option<i32>,
    state: Option<String>,
    selected: Option<Identity>,
    visible: Vec<usize>,
    counts: BTreeMap<String, usize>,
}

impl Panel {
    pub(crate) fn update(&mut self, view: View, latest: bool) {
        if latest {
            self.cutoff.clear();
        }
        self.years = view
            .events
            .iter()
            .map(|event| event.closed_on.year())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .rev()
            .collect();
        self.states = view
            .events
            .iter()
            .map(|event| event.state.clone())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        self.view = Some(view);
        if self.year.is_some_and(|year| !self.years.contains(&year)) {
            self.year = None;
        }
        if self
            .state
            .as_ref()
            .is_some_and(|state| !self.states.contains(state))
        {
            self.state = None;
        }
        self.filter();
    }

    pub(crate) fn open(&self) -> Action {
        Action::Read(self.cutoff.clone())
    }

    fn filter(&mut self) {
        self.counts.clear();
        self.visible.clear();
        if let Some(view) = &self.view {
            for (index, event) in view.events.iter().enumerate() {
                if self.year.is_some_and(|year| event.closed_on.year() != year) {
                    continue;
                }
                *self.counts.entry(event.state.clone()).or_default() += 1;
                if self
                    .state
                    .as_deref()
                    .is_none_or(|state| event.state == state)
                {
                    self.visible.push(index);
                }
            }
            if self.selected.is_some_and(|id| {
                !self
                    .visible
                    .iter()
                    .any(|&index| view.events[index].identity == id)
            }) {
                self.selected = None;
            }
        }
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        if ui.add(primary_button("Refresh FDIC records")).clicked() {
            return Some(Action::Refresh);
        }
        if ui.button("Import source files…").clicked()
            && let Some(closures) = rfd::FileDialog::new()
                .set_title("Choose the FDIC closure list")
                .add_filter("FDIC closure list", &["csv"])
                .pick_file()
            && let Some(bankfind) = rfd::FileDialog::new()
                .set_title("Choose the BankFind response")
                .add_filter("BankFind response", &["json"])
                .pick_file()
        {
            return Some(Action::Import(closures, bankfind));
        }
        ui.add_space(10.0);
        let label = ui.label("Known by (UTC)");
        let input = ui
            .add(egui::TextEdit::singleline(&mut self.cutoff).hint_text("Latest or YYYY-MM-DD"))
            .labelled_by(label.id);
        if ui.button("Open saved edition").clicked()
            || (input.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)))
        {
            return Some(self.open());
        }
        None
    }

    pub(crate) fn workspace(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("U.S. bank failures");
        ui.label("Closures recorded by the FDIC, grouped by where each bank was headquartered.");
        let Some(receipt) = self.view.as_ref().and_then(|view| view.receipt.as_ref()) else {
            ui.add_space(8.0);
            ui.label(
                if self.view.as_ref().is_some_and(|view| {
                    view.known_by < chrono::Utc::now() - chrono::TimeDelta::seconds(10)
                }) {
                    "This workspace had no FDIC edition by that cutoff."
                } else {
                    "Refresh the FDIC records or import the two source files to get started."
                },
            );
            ui.hyperlink_to("FDIC closure list", failures::SOURCE_URL);
            return None;
        };
        ui.label(
            RichText::new(format!(
                "Edition received {} UTC",
                receipt.received_at.format("%d %b %Y · %H:%M")
            ))
            .small()
            .color(MUTED),
        );

        ui.add_space(12.0);
        let prior_year = self.year;
        let prior_state = self.state.clone();
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("failure-year")
                .selected_text(
                    self.year
                        .map_or_else(|| "All closing years".into(), |year| year.to_string()),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.year, None, "All closing years");
                    for &year in &self.years {
                        ui.selectable_value(&mut self.year, Some(year), year.to_string());
                    }
                });
            egui::ComboBox::from_id_salt("failure-state")
                .selected_text(self.state.as_deref().unwrap_or("All headquarters"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.state, None, "All headquarters");
                    for state in &self.states {
                        ui.selectable_value(&mut self.state, Some(state.clone()), state);
                    }
                });
        });
        if prior_year != self.year || prior_state != self.state {
            self.filter();
        }
        ui.add_space(10.0);
        ui.strong("Closures by headquarters state");
        if let Some(state) = self.state_map(ui) {
            self.state = if self.state.as_deref() == Some(state) {
                None
            } else {
                Some(state.into())
            };
            self.filter();
        }
        ui.add_space(12.0);

        let view = self.view.as_ref()?;
        let receipt = view.receipt.as_ref().expect("loaded edition");
        ui.strong(format!("{} closures in this view", self.visible.len()));
        if self.visible.is_empty() {
            ui.label("No closures match this selection.");
        } else {
            egui::ScrollArea::vertical()
                .id_salt("failure-list")
                .max_height(259.0)
                .show_rows(ui, 22.0, self.visible.len(), |ui, rows| {
                    for row in rows {
                        let event = &view.events[self.visible[row]];
                        let label = format!(
                            "{}  ·  {}  ·  {}, {}",
                            event.closed_on, event.name, event.city, event.state
                        );
                        if ui
                            .selectable_label(self.selected == Some(event.identity), label)
                            .clicked()
                        {
                            self.selected = Some(event.identity);
                        }
                    }
                });
        }
        if let Some(event) = self
            .selected
            .and_then(|id| view.events.iter().find(|event| event.identity == id))
        {
            show_event(ui, event);
        }
        ui.collapsing("Source coverage and checksums", |ui| {
            ui.label(format!("{} closure-list records. BankFind matched {} of them.", receipt.closure_list_events, receipt.matched_events));
            ui.label(format!("BankFind index created {} UTC", receipt.bankfind_index_created_at.format("%d %b %Y · %H:%M")));
            ui.label("The dates above show when banks closed. The edition receipt shows when these files reached this workspace.");
            ui.monospace(&receipt.content_sha256);
            ui.hyperlink_to("FDIC closure list", failures::SOURCE_URL);
            ui.hyperlink_to("BankFind definitions", failures::BANKFIND_URL);
        });

        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            for (label, ext) in [("Save CSV…", "csv"), ("Save JSON…", "json")] {
                if ui.button(label).clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Bank failures", &[ext])
                        .set_file_name(format!("beacon-bank-failures.{ext}"))
                        .save_file()
                {
                    let mut selected = view.clone();
                    let from = self
                        .year
                        .and_then(|year| NaiveDate::from_ymd_opt(year, 1, 1));
                    let through = self
                        .year
                        .and_then(|year| NaiveDate::from_ymd_opt(year, 12, 31));
                    selected
                        .select(self.state.as_deref(), from, through)
                        .expect("checked view filters");
                    action = Some(Action::Export(Box::new(selected), path, ext == "csv"));
                }
            }
        });
        action
    }

    fn state_map(&self, ui: &mut egui::Ui) -> Option<&'static str> {
        let mut clicked = None;
        egui::ScrollArea::horizontal()
            .id_salt("failure-states")
            .show(ui, |ui| {
                egui::Grid::new("us-headquarters")
                    .spacing([3.0, 3.0])
                    .show(ui, |ui| {
                        for row in failures::STATE_TILES {
                            for &state in row {
                                let size = egui::vec2(38.0, 33.0);
                                if state.is_empty() {
                                    ui.allocate_space(size);
                                } else {
                                    let number =
                                        self.counts.get(state).copied().unwrap_or_default();
                                    let selected = self.state.as_deref() == Some(state);
                                    let shade = if selected {
                                        ACCENT
                                    } else if number > 0 {
                                        ACCENT.gamma_multiply(
                                            0.14 + 0.13 * (number as f32).log10().min(2.0),
                                        )
                                    } else {
                                        ui.visuals().faint_bg_color
                                    };
                                    let text = format!("{state}\n{number}");
                                    let label = if selected {
                                        RichText::new(text).small().color(egui::Color32::WHITE)
                                    } else {
                                        RichText::new(text).small()
                                    };
                                    if ui
                                        .add_sized(
                                            size,
                                            egui::Button::new(label).fill(shade).selected(selected),
                                        )
                                        .on_hover_text(format!("{state} · {number} closures"))
                                        .clicked()
                                    {
                                        clicked = Some(state);
                                    }
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        clicked
    }
}

fn show_event(ui: &mut egui::Ui, event: &Failure) {
    ui.group(|ui| {
        ui.strong(&event.name);
        ui.label(format!(
            "Closed {} · {}, {}",
            event.closed_on, event.city, event.state
        ));
        if let (Some(certificate), Some(fund)) = (event.certificate, event.fund) {
            ui.label(format!(
                "FDIC certificate {certificate} · Resolution fund {fund}"
            ));
        }
        if let Some(acquirer) = &event.acquiring_institution {
            ui.label(format!("Acquirer · {acquirer}"));
        }
        if let Some(details) = &event.bankfind {
            for (label, dollars) in [
                (
                    "Last reported assets",
                    details.last_assets_usd.map(|value| value as f64),
                ),
                (
                    "Last reported deposits",
                    details.last_deposits_usd.map(|value| value as f64),
                ),
                (
                    "Estimated resolution loss",
                    details.estimated_loss_usd.map(|value| value as f64),
                ),
            ] {
                if let Some(dollars) = dollars {
                    let amount = if dollars.abs() >= 1e9 {
                        format!("USD {:.2} billion", dollars / 1e9)
                    } else {
                        format!("USD {:.2} million", dollars / 1e6)
                    };
                    ui.label(format!("{label} · {amount}"));
                } else {
                    ui.label(format!("{label} · Unavailable"));
                }
            }
        } else {
            ui.label("BankFind figures are still unavailable for this closure.");
        }
    });
}

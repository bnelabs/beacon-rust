use std::path::PathBuf;
use std::sync::Arc;

use beacon_core::custom_source::{Checked, FieldMatch, Format, Source, View};
use beacon_core::monitoring::Freshness;
use beacon_core::{Cadence, Unit};
use eframe::egui::{self, RichText};

use crate::custom_sources::{Auth, AuthKind};
use crate::desktop::{MUTED, primary_button, utc};

pub(crate) enum Action {
    List,
    Show(String, String),
    Preview(Box<Source>, Option<PathBuf>, Option<Auth>),
    Save(Box<Checked>),
    Refresh(String, Option<Auth>),
    Export(Arc<View>, PathBuf, bool),
}

#[derive(Default)]
pub(crate) struct Panel {
    sources: Vec<Source>,
    selected: String,
    pub(crate) view: Option<Arc<View>>,
    pub(crate) preview: Option<Box<Checked>>,
    form: Option<Source>,
    cutoff: String,
    secret: String,
    auth_kind: AuthKind,
}

impl Panel {
    pub(crate) fn sources(&mut self, sources: Vec<Source>) {
        self.sources = sources;
        if self.selected.is_empty()
            && let Some(source) = self.sources.first()
        {
            self.selected.clone_from(&source.id);
        }
    }

    pub(crate) fn saved(&mut self, view: Arc<View>) {
        self.selected.clone_from(&view.source.id);
        if !self
            .sources
            .iter()
            .any(|source| source.id == view.source.id)
        {
            self.sources.push(view.source.clone());
        }
        self.view = Some(view);
    }

    fn auth(&mut self) -> Option<Auth> {
        let secret = std::mem::take(&mut self.secret);
        (!secret.is_empty()).then_some(Auth {
            kind: self.auth_kind,
            secret,
        })
    }

    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Your data sources");
        ui.label(RichText::new("Check a CSV or JSON data feed before saving it. You choose the series, the dates and the units.").color(MUTED));
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(primary_button("Use Treasury Bills settings"))
                .clicked()
            {
                self.form = Some(Source::treasury());
                self.secret.clear();
                self.preview = None;
            }
            if ui.button("Set up a different source").clicked() {
                self.form = Some(Source::default());
                self.secret.clear();
                self.preview = None;
            }
            ui.hyperlink_to("US Treasury source", Source::treasury().source_page);
        });

        let mut action = None;
        if !self.sources.is_empty() {
            ui.add_space(8.0);
            let title = self
                .sources
                .iter()
                .find(|source| source.id == self.selected)
                .map_or_else(
                    || "Choose a saved source".to_owned(),
                    |source| source.title.clone(),
                );
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("custom_saved_sources")
                    .selected_text(title)
                    .show_ui(ui, |ui| {
                        for source in &self.sources {
                            if ui
                                .selectable_value(
                                    &mut self.selected,
                                    source.id.clone(),
                                    &source.title,
                                )
                                .changed()
                            {
                                self.secret.clear();
                                self.view = None;
                            }
                        }
                    });
                let label = ui.label("Known by (UTC)");
                ui.add(
                    egui::TextEdit::singleline(&mut self.cutoff)
                        .hint_text("Now or YYYY-MM-DD")
                        .desired_width(145.0),
                )
                .labelled_by(label.id);
                if ui.button("View saved source").clicked() {
                    action = Some(Action::Show(self.selected.clone(), self.cutoff.clone()));
                }
                if ui.button("Refresh saved source").clicked() {
                    self.cutoff.clear();
                    action = Some(Action::Refresh(self.selected.clone(), self.auth()));
                }
            });
        }

        let mut preview = None;
        if let Some(source) = &mut self.form {
            ui.separator();
            ui.strong("Source settings");
            field(ui, "Name", &mut source.title);
            field(ui, "HTTPS data address", &mut source.endpoint);
            ui.horizontal_wrapped(|ui| {
                let old = source.format;
                choices(
                    ui,
                    "Format",
                    "custom_format",
                    &mut source.format,
                    &[(Format::Json, "JSON"), (Format::Csv, "CSV")],
                );
                if source.format != old {
                    source.rows_path = if source.format == Format::Json {
                        "/data".into()
                    } else {
                        String::new()
                    };
                }
                choices(
                    ui,
                    "Frequency",
                    "custom_cadence",
                    &mut source.cadence,
                    &[
                        (Cadence::Daily, "Daily"),
                        (Cadence::Monthly, "Monthly"),
                        (Cadence::Quarterly, "Quarterly"),
                        (Cadence::Annual, "Annual"),
                        (Cadence::Irregular, "Irregular"),
                    ],
                );
            });
            egui::CollapsingHeader::new("Series identity, fields and units")
                .default_open(source.id.is_empty())
                .show(ui, |ui| {
                    field(ui, "Source ID", &mut source.id);
                    field(ui, "Provider ID", &mut source.provider);
                    field(ui, "Series key", &mut source.series_key);
                    field(
                        ui,
                        "Source information page (optional)",
                        &mut source.source_page,
                    );
                    choices(ui, "Unit", "custom_unit", &mut source.unit, UNITS);
                    if source.format == Format::Json {
                        field(
                            ui,
                            "JSON rows path (blank for a top-level list)",
                            &mut source.rows_path,
                        );
                    }
                    field(ui, "Date field (YYYY-MM-DD)", &mut source.period_field);
                    field(ui, "Value field", &mut source.value_field);
                    field(
                        ui,
                        "Publication timestamp field (optional)",
                        &mut source.published_field,
                    );
                    matching(
                        ui,
                        &mut source.select,
                        "Keep rows where a field matches (optional)",
                    );
                    matching(
                        ui,
                        &mut source.unit_check,
                        "Verify the provider's unit field (optional)",
                    );
                    ui.horizontal(|ui| {
                        ui.label("Mark as stale after");
                        ui.add(
                            egui::DragValue::new(&mut source.fresh_days)
                                .range(1..=3660)
                                .suffix(" days"),
                        );
                    });
                });
            ui.horizontal_wrapped(|ui| {
                if ui.add(primary_button("Preview source")).clicked() {
                    preview = Some((source.clone(), None));
                }
                if ui.button("Preview a downloaded file…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("CSV or JSON response", &["csv", "json"])
                        .pick_file()
                {
                    preview = Some((source.clone(), Some(path)));
                }
            });
        }
        if self.form.is_some() || !self.sources.is_empty() {
            ui.collapsing("Access key for the next request (optional)", |ui| {
                choices(ui, "Key type", "custom_auth_kind", &mut self.auth_kind, &[
                    (AuthKind::Bearer, "Bearer token"), (AuthKind::ApiKey, "X-API-Key"),
                ]);
                let label = ui.label("Access key");
                ui.add(egui::TextEdit::singleline(&mut self.secret).password(true)).labelled_by(label.id);
                ui.label(RichText::new("Sent only with the next online request. Saved source settings and backups omit the key.").color(MUTED));
            });
        }
        if let Some((source, path)) = preview {
            self.preview = None;
            let auth = if path.is_none() { self.auth() } else { None };
            return Some(Action::Preview(Box::new(source), path, auth));
        }

        let mut save_preview = false;
        if let Some(checked) = &self.preview {
            let preview = &checked.preview;
            ui.separator();
            ui.strong(format!("Preview · {}", checked.source.title));
            ui.label(format!(
                "{} of {} rows · {} blank values · {} to {}",
                preview.selected_rows,
                preview.checked_rows,
                preview.missing_values,
                preview.first_period,
                preview.latest_period
            ));
            if let Some(gaps) = preview.unreported_periods {
                ui.label(format!("{gaps} unreported periods inside the date range"));
            }
            for row in &preview.sample {
                value_row(ui, row.period, row.value, checked.source.unit);
            }
            save_preview = ui
                .add(primary_button("Save this source and data"))
                .clicked();
        }
        if save_preview && let Some(preview) = self.preview.take() {
            return Some(Action::Save(preview));
        }
        if let Some(view) = &self.view {
            ui.separator();
            ui.heading(&view.source.title);
            let freshness = match view.freshness {
                Freshness::Fresh => "Current within the chosen freshness limit",
                Freshness::Stale => "Older than the chosen freshness limit",
                Freshness::Unavailable => "No values were available at this cutoff",
            };
            ui.label(format!(
                "{} saved dates · {} blank values · {freshness}",
                view.observations.len(),
                view.missing_values
            ));
            if let Some(check) = &view.last_check {
                ui.label(format!("{} · {}", check.detail, utc(check.at)));
            }
            for row in view.observations.iter().rev().take(8) {
                value_row(
                    ui,
                    row.observation.period,
                    row.observation.value,
                    view.source.unit,
                );
            }
            ui.collapsing("Source evidence", |ui| {
                ui.label(format!("{} · {}", view.source.provider, view.source.series_key));
                ui.label(format!("Known by {}", utc(view.cutoff)));
                ui.monospace(&view.input_digest);
                if let Some(row) = view.observations.last() {
                    ui.label(format!("First seen {} · Revision {}", utc(row.first_seen_at), row.observation.revision));
                    if let Some(at) = row.observation.published_at {
                        ui.label(format!("Published {}", utc(at)));
                    } else {
                        ui.label("Publication time unavailable. The cutoff uses local receipt and certification.");
                    }
                    ui.monospace(&row.response_sha256);
                }
            });
            ui.horizontal_wrapped(|ui| {
                for (label, format, csv) in
                    [("Save CSV…", "csv", true), ("Save JSON…", "json", false)]
                {
                    if ui.button(label).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter(format, &[format])
                            .set_file_name(format!("{}.{}", view.source.id, format))
                            .save_file()
                    {
                        action = Some(Action::Export(Arc::clone(view), path, csv));
                    }
                }
            });
        }
        action
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String) {
    let label = ui.label(label);
    ui.add(egui::TextEdit::singleline(value).desired_width(580.0))
        .labelled_by(label.id);
}

fn matching(ui: &mut egui::Ui, rule: &mut FieldMatch, label: &str) {
    ui.collapsing(label, |ui| {
        field(ui, "Field", &mut rule.field);
        field(ui, "Exact value", &mut rule.value);
    });
}

fn choices<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    label: &str,
    id: &'static str,
    current: &mut T,
    choices: &[(T, &str)],
) {
    ui.label(label);
    egui::ComboBox::from_id_salt(id)
        .selected_text(
            choices
                .iter()
                .find(|(value, _)| value == current)
                .map_or("", |(_, label)| *label),
        )
        .show_ui(ui, |ui| {
            for (value, label) in choices {
                ui.selectable_value(current, *value, *label);
            }
        });
}

fn value_row(ui: &mut egui::Ui, period: chrono::NaiveDate, value: Option<f64>, unit: Unit) {
    let value = value.map_or_else(
        || "Unavailable".into(),
        |value| format!("{value} {}", unit.as_str().replace('_', " ")),
    );
    ui.label(format!("{period}   {value}"));
}

const UNITS: &[(Unit, &str)] = &[
    (Unit::Percent, "Percent"),
    (Unit::PercentOfGdp, "Percent of GDP"),
    (Unit::PercentagePoints, "Percentage points"),
    (Unit::BasisPoints, "Basis points"),
    (Unit::Usd, "US dollars"),
    (Unit::UsdBillions, "Billions of US dollars"),
    (Unit::Eur, "Euros"),
    (Unit::Gbp, "British pounds"),
    (Unit::Jpy, "Japanese yen"),
    (Unit::Chf, "Swiss francs"),
    (Unit::Try, "Turkish lira"),
    (Unit::Cad, "Canadian dollars"),
    (Unit::Aud, "Australian dollars"),
    (Unit::Ratio, "Ratio"),
    (Unit::Index, "Index"),
    (Unit::Index1982To1984, "Index (1982–84 = 100)"),
    (Unit::Count, "Count"),
    (Unit::Contracts, "Contracts"),
];

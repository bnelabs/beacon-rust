use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::Arc;

use beacon_core::custom_source::Source;
use beacon_core::outlook::monthly::{METHODS, Plan, Reason, Report};
use chrono::NaiveDate;
use eframe::egui::{self, RichText};

use crate::desktop::{MUTED, primary_button, utc};
use crate::desktop_outlook::{forecast_chart, workbook_fields};

const DATE_LABELS: [&str; 5] = [
    "First fitting month",
    "First range setting month",
    "Last range setting month",
    "First evaluation month",
    "Last evaluation month",
];

pub(crate) enum Action {
    LoadSources,
    Reference(Vec<PathBuf>),
    Fit {
        target: String,
        signals: Vec<String>,
        months: [String; 5],
    },
    Open(PathBuf),
    Save(Arc<Report>, PathBuf, bool),
}

pub(crate) struct Panel {
    files: [Option<PathBuf>; 3],
    pub(crate) sources: Option<Vec<Source>>,
    target: String,
    companions: BTreeSet<String>,
    months: [String; 5],
    pub(crate) report: Option<Arc<Report>>,
    inspected: Option<NaiveDate>,
}

impl Default for Panel {
    fn default() -> Self {
        let plan = Plan::REFERENCE;
        Self {
            files: Default::default(),
            sources: None,
            target: String::new(),
            companions: BTreeSet::new(),
            months: [
                plan.from,
                plan.calibration_from,
                plan.calibration_through,
                plan.evaluation_from,
                plan.through,
            ]
            .map(|month| month.format("%Y-%m").to_string()),
            report: None,
            inspected: None,
        }
    }
}

impl Panel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(primary_button("Run the public payroll study"))
                .clicked()
            {
                action = Some(Action::Reference(Vec::new()));
            }
            if ui.button("Choose from saved sources").clicked() {
                action = Some(Action::LoadSources);
            }
            if ui.button("Open saved result…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Monthly forecast", &["json"])
                    .pick_file()
            {
                action = Some(Action::Open(path));
            }
        });
        if let Some(workbooks) = workbook_fields(ui, &mut self.files) {
            action = Some(Action::Reference(workbooks));
        }
        if self.sources.is_some()
            && let Some(choose) = self.saved_sources(ui)
        {
            action = Some(choose);
        }
        if let Some(report) = &self.report {
            ui.separator();
            show_report(ui, report, &mut self.inspected);
            ui.horizontal_wrapped(|ui| {
                for (label, file, inputs) in [
                    ("Save result JSON…", "BEACON-monthly-forecast.json", false),
                    ("Save inputs JSON…", "BEACON-monthly-inputs.json", true),
                ] {
                    if ui.button(label).clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .set_file_name(file)
                            .save_file()
                    {
                        action = Some(Action::Save(Arc::clone(report), path, inputs));
                    }
                }
            });
        }
        action
    }

    fn saved_sources(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        let sources = self.sources.as_ref()?;
        ui.separator();
        ui.strong("Build from saved sources");
        if sources.len() < 2 {
            ui.label("Save at least two feeds in Monitoring → Your data sources.");
            return None;
        }
        if !sources.iter().any(|source| source.id == self.target) {
            self.target.clone_from(&sources[0].id);
        }
        self.companions
            .retain(|id| id != &self.target && sources.iter().any(|source| &source.id == id));
        let selected_title = sources
            .iter()
            .find(|source| source.id == self.target)
            .map_or("Choose a source", |source| &source.title);
        ui.horizontal_wrapped(|ui| {
            ui.label("Target");
            egui::ComboBox::from_id_salt("monthly_target")
                .selected_text(selected_title)
                .show_ui(ui, |ui| {
                    for source in sources {
                        ui.selectable_value(&mut self.target, source.id.clone(), &source.title);
                    }
                });
        });
        self.companions.remove(&self.target);
        ui.label("Additional signals");
        for source in sources.iter().filter(|source| source.id != self.target) {
            let mut chosen = self.companions.contains(&source.id);
            if ui
                .add_enabled(
                    chosen || self.companions.len() < 7,
                    egui::Checkbox::new(&mut chosen, &source.title),
                )
                .changed()
            {
                if chosen {
                    self.companions.insert(source.id.clone());
                } else {
                    self.companions.remove(&source.id);
                }
            }
        }
        ui.label(RichText::new("A feed enters the study only after BEACON received and checked it. Older observations downloaded today keep today's receipt.").color(MUTED));
        egui::CollapsingHeader::new("Choose the fitting, range and evaluation months")
            .default_open(true)
            .show(ui, |ui| {
                for (label, date) in DATE_LABELS.into_iter().zip(&mut self.months) {
                    ui.horizontal_wrapped(|ui| {
                        let title = ui.label(label);
                        ui.add(
                            egui::TextEdit::singleline(date)
                                .hint_text("YYYY-MM")
                                .desired_width(105.0),
                        )
                        .labelled_by(title.id);
                    });
                }
            });
        ui.add_enabled(
            !self.companions.is_empty(),
            primary_button("Check and fit saved sources"),
        )
        .clicked()
        .then(|| Action::Fit {
            target: self.target.clone(),
            signals: self.companions.iter().cloned().collect(),
            months: self.months.clone(),
        })
    }
}

fn show_report(ui: &mut egui::Ui, report: &Report, inspected: &mut Option<NaiveDate>) {
    let target = report
        .sources
        .iter()
        .find(|source| source.id == report.input.target)
        .map_or(report.input.target.as_str(), |source| &source.name);
    ui.heading(target);
    ui.label(format!(
        "{} evaluation months · {} range setting months · {} excluded",
        report.evaluation.len(),
        report.calibration.len(),
        report.excluded.len()
    ));
    if let Some(metric) = report.metrics.last() {
        ui.strong(format!(
            "Boosted trees averaged {:.3} error in {}. {} of {} observations fell in the forecast range.",
            metric.mean_absolute_error, report.forecast_unit, metric.covered, report.evaluation.len()
        ));
        ui.label(if report.retrospective_pass {
            "Met the historical requirements. A future test is still needed."
        } else {
            "Below the preset standard for this historical comparison."
        });
        let points: Vec<_> = report
            .evaluation
            .iter()
            .map(|row| (row.origin, row.observed, row.predictions[METHODS.len() - 1]))
            .collect();
        forecast_chart(ui, &points, "Boosted trees");
        egui::ScrollArea::horizontal()
            .id_salt("monthly_scores")
            .show(ui, |ui| {
                egui::Grid::new("monthly_score_table")
                    .striped(true)
                    .show(ui, |ui| {
                        for text in ["Method", "Average error", "Inside range", "Range width"] {
                            ui.strong(text);
                        }
                        ui.end_row();
                        for row in &report.metrics {
                            ui.label(METHODS[row.method]);
                            ui.monospace(format!("{:.3}", row.mean_absolute_error));
                            ui.monospace(format!("{} of {}", row.covered, report.evaluation.len()));
                            ui.monospace(format!("{:.3}", 2.0 * row.range_half_width));
                            ui.end_row();
                        }
                    });
            });
    } else {
        ui.label("The selected history did not supply 24 range setting months and 48 evaluation months with enough earlier examples.");
    }
    if !report.evaluation.is_empty() {
        ui.collapsing("Inspect an evaluation month", |ui| {
            let selected = report
                .evaluation
                .iter()
                .find(|row| Some(row.origin) == *inspected)
                .or_else(|| report.evaluation.last())
                .expect("available case");
            let mut origin = selected.origin;
            egui::ComboBox::from_id_salt("monthly_date")
                .selected_text(origin.format("%Y-%m").to_string())
                .show_ui(ui, |ui| {
                    for case in &report.evaluation {
                        ui.selectable_value(
                            &mut origin,
                            case.origin,
                            case.origin.format("%Y-%m").to_string(),
                        );
                    }
                });
            *inspected = Some(origin);
            let case = report
                .evaluation
                .iter()
                .find(|row| row.origin == origin)
                .expect("selected case");
            ui.label(format!(
                "Observed {:.3} · Boosted trees {:.3}",
                case.observed,
                case.predictions[METHODS.len() - 1]
            ));
            ui.label(format!(
                "{} earlier cases · Latest training outcome known by {}",
                case.training_cases,
                utc(case.latest_training_label)
            ));
            ui.label(format!(
                "Observed outcome checked by {}",
                utc(case.outcome_known_by)
            ));
            for (index, source) in report.sources.iter().enumerate() {
                ui.label(format!(
                    "{} · one month {:.3}, three months {:.3} · {} tree splits",
                    source.name,
                    case.features[2 * index],
                    case.features[2 * index + 1],
                    case.splits[2 * index] + case.splits[2 * index + 1]
                ));
            }
        });
    }
    ui.collapsing("Source coverage, missing dates and uncertainty", |ui| {
        ui.monospace(&report.input_sha256);
        for source in &report.sources {
            ui.label(format!(
                "{} · {} of {} months with both signals",
                source.name, source.complete_months, source.examined_months
            ));
        }
        for row in &report.comparisons {
            ui.label(format!(
                "Error difference versus {} · {:.3} to {:.3} (95%)",
                METHODS[row.reference], row.lower_95, row.upper_95
            ));
        }
        for row in report.excluded.iter().take(30) {
            let detail = match &row.reason {
                Reason::MissingSignals { sources } => {
                    format!("Missing signal from {}", sources.join(", "))
                }
                Reason::MissingOutcome => "The next release was unavailable".into(),
                Reason::MissingSeason => "The year-earlier comparison was unavailable".into(),
                Reason::InsufficientHistory => "Too few earlier examples".into(),
            };
            ui.label(format!("{} · {detail}", row.origin.format("%Y-%m")));
        }
        if report.excluded.len() > 30 {
            ui.label("The exported report lists all excluded months.");
        }
    });
}

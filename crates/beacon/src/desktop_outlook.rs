use std::path::PathBuf;
use std::sync::Arc;

use beacon_core::outlook::{Archive, METHODS, Report, Section};
use eframe::egui::{self, Color32, RichText, Stroke};

use crate::desktop::{ACCENT, INK, MUTED, primary_button};

#[derive(Default)]
pub(crate) struct Panel {
    files: [Option<PathBuf>; 3],
    pub(crate) report: Option<Arc<Report>>,
    selection: usize,
}

pub(crate) enum Action {
    Fit(Vec<PathBuf>),
    Open(PathBuf),
    Save(Arc<Report>, PathBuf),
}

impl Panel {
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label("Compare one- and three-month forecasts for production, housing and payrolls. The study uses the releases available at each forecast date.");
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui.add(primary_button("Run official study")).clicked() {
                action = Some(Action::Fit(Vec::new()));
            }
            if ui.button("Open saved study…").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("Forecast study (JSON)", &["json"])
                    .pick_file()
            {
                action = Some(Action::Open(path));
            }
        });
        if let Some(paths) = workbook_fields(ui, &mut self.files) {
            action = Some(Action::Fit(paths));
        }
        if let Some(report) = &self.report {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                egui::ComboBox::from_id_salt("outlook_section")
                    .selected_text(section_label(&report.sections[self.selection]))
                    .show_ui(ui, |ui| {
                        for (i, section) in report.sections.iter().enumerate() {
                            ui.selectable_value(&mut self.selection, i, section_label(section));
                        }
                    });
                if ui.button("Save study JSON…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Forecast study (JSON)", &["json"])
                        .set_file_name("BEACON-forecast-study.json")
                        .save_file()
                {
                    action = Some(Action::Save(Arc::clone(report), path));
                }
            });
            let section = &report.sections[self.selection];
            show_section(ui, section);
            ui.collapsing("Source and replay details", |ui| {
                for archive in &report.input.archives {
                    ui.label(format!("{} · {} archived months · received {}",
                        archive.indicator.label(), archive.vintages.len(), archive.acquired_at));
                    ui.monospace(&archive.workbook_sha256);
                }
                ui.label(format!("Recipe {}", report.recipe));
                ui.monospace(&report.input_sha256);
                ui.hyperlink_to("Read the preset comparison rules", "https://github.com/bnelabs/beacon-rust/blob/main/docs/reviews/multisource-forecast.md");
            });
        }
        action
    }
}

pub(crate) fn workbook_fields(
    ui: &mut egui::Ui,
    files: &mut [Option<PathBuf>; 3],
) -> Option<Vec<PathBuf>> {
    ui.collapsing("Use workbooks you downloaded", |ui| {
        for (index, indicator) in Archive::sources().enumerate() {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(format!(
                        "Choose {} workbook…",
                        indicator.label().to_lowercase()
                    ))
                    .clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Original workbook", &["xlsx"])
                        .pick_file()
                {
                    files[index] = Some(path);
                }
                if let Some(file) = files[index].as_deref().and_then(|path| path.file_name()) {
                    ui.label(file.to_string_lossy());
                }
                ui.hyperlink_to("Source", indicator.source());
            });
        }
        let chosen = files.iter().cloned().collect::<Option<Vec<_>>>();
        if ui
            .add_enabled(
                chosen.is_some(),
                egui::Button::new("Run with selected workbooks"),
            )
            .clicked()
        {
            chosen
        } else {
            None
        }
    })
    .body_returned
    .flatten()
}

fn section_label(section: &Section) -> String {
    format!(
        "{} · {} month{}",
        section.indicator.label(),
        section.horizon,
        if section.horizon == 1 { "" } else { "s" }
    )
}

fn show_section(ui: &mut egui::Ui, section: &Section) {
    ui.add_space(5.0);
    ui.label(format!(
        "{} later dates · {} earlier range checks · {} excluded",
        section.evaluation.len(),
        section.calibration.len(),
        section.exclusions.len()
    ));
    if section.metrics.is_empty() {
        ui.label("This selection needs at least 24 earlier range checks and 48 later dates.");
        return;
    }
    let candidate = &section.metrics[METHODS.len() - 1];
    ui.label(
        RichText::new(format!(
            "Similar earlier conditions · {:.2} average error · {} of {} inside the range",
            candidate.mean_absolute_error,
            candidate.covered,
            section.evaluation.len()
        ))
        .strong(),
    );
    ui.label(RichText::new("Historical comparison. Errors and widths are in log percent. A smaller error is better.").small().color(MUTED));
    graph(ui, section);
    egui::ScrollArea::horizontal()
        .id_salt("forecast_comparison_scroll")
        .show(ui, |ui| {
            egui::Grid::new("forecast_comparison")
                .num_columns(4)
                .striped(true)
                .show(ui, |ui| {
                    for title in ["Method", "Average error", "Inside range", "Range width"] {
                        ui.strong(title);
                    }
                    ui.end_row();
                    for metric in &section.metrics {
                        ui.label(METHODS[metric.method]);
                        ui.monospace(format!("{:.3}", metric.mean_absolute_error));
                        ui.monospace(format!(
                            "{} of {}",
                            metric.covered,
                            section.evaluation.len()
                        ));
                        ui.monospace(format!("{:.3}", 2.0 * metric.range_half_width));
                        ui.end_row();
                    }
                });
        });
    ui.label(if section.retrospective_pass {
        "The candidate met this historical comparison's error and coverage thresholds."
    } else {
        "The candidate fell short of the preset error or coverage thresholds in this comparison."
    });
    ui.collapsing("Uncertainty and missing months", |ui| {
        for comparison in &section.comparisons {
            ui.label(format!(
                "Error difference versus {} · {:+.3} · 95% interval {:+.3} to {:+.3}",
                METHODS[comparison.reference],
                comparison.mean_difference,
                comparison.lower_95,
                comparison.upper_95
            ));
        }
        for entry in &section.exclusions {
            use beacon_core::outlook::ExclusionReason::*;
            let reason = match entry.reason {
                MissingFeatures => "A recent growth signal was unavailable",
                MissingOutcome => "The scheduled later value was unavailable",
                MissingSeason => "The year-earlier comparison was unavailable",
                InsufficientTraining => "Too few earlier observations for comparison",
            };
            ui.label(format!("{} · {reason}", entry.origin.format("%Y-%m")));
        }
    });
}

fn graph(ui: &mut egui::Ui, section: &Section) {
    let method = METHODS.len() - 1;
    let points: Vec<_> = section
        .evaluation
        .iter()
        .map(|row| (row.origin, row.observed, row.predictions[method]))
        .collect();
    forecast_chart(ui, &points, METHODS[method]);
}

pub(crate) fn forecast_chart(
    ui: &mut egui::Ui,
    points: &[(chrono::NaiveDate, f64, f64)],
    model: &str,
) {
    let (Some(&(first, _, _)), Some(&(last, _, _))) = (points.first(), points.last()) else {
        return;
    };
    let (minimum, maximum) =
        points
            .iter()
            .fold((0.0_f64, 0.0_f64), |(lo, hi), &(_, observed, forecast)| {
                (
                    lo.min(observed).min(forecast),
                    hi.max(observed).max(forecast),
                )
            });
    let (response, painter) = ui.allocate_painter(
        egui::vec2(ui.available_width().max(100.0), 115.0),
        egui::Sense::hover(),
    );
    let rect = response.rect.shrink(5.0);
    let span = (last - first).num_days().max(1) as f64;
    let height = (maximum - minimum).max(0.1);
    let location = |day: chrono::NaiveDate, number: f64| {
        egui::pos2(
            rect.left() + rect.width() * ((day - first).num_days() as f64 / span) as f32,
            rect.bottom() - rect.height() * ((number - minimum) / height) as f32,
        )
    };
    painter.line_segment(
        [location(first, 0.0), location(last, 0.0)],
        Stroke::new(1.0, Color32::from_gray(180)),
    );
    for pair in points
        .windows(2)
        .filter(|pair| (pair[1].0 - pair[0].0).num_days() <= 31)
    {
        painter.line_segment(
            [
                location(pair[0].0, pair[0].1),
                location(pair[1].0, pair[1].1),
            ],
            Stroke::new(1.8, INK),
        );
        painter.line_segment(
            [
                location(pair[0].0, pair[0].2),
                location(pair[1].0, pair[1].2),
            ],
            Stroke::new(1.7, ACCENT),
        );
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("Observed").color(INK).strong());
        ui.label(RichText::new(model).color(ACCENT).strong());
        ui.label(format!(
            "{} to {}",
            first.format("%Y-%m"),
            last.format("%Y-%m")
        ));
    });
}

use beacon_core::portfolio::{Case, Report, UnwindRequest};
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, MUTED, primary_button};

#[derive(Default)]
pub(crate) struct Panel {
    ranked_pairs: Vec<usize>,
    ranked_instruments: Vec<usize>,
    instrument: String,
    minimum_percent: f64,
}

impl Panel {
    pub(crate) fn update(&mut self, report: &Report) {
        self.ranked_pairs = (0..report.pairs.len()).collect();
        self.ranked_pairs.sort_by(|&a, &b| {
            report.pairs[b]
                .signed_cosine
                .total_cmp(&report.pairs[a].signed_cosine)
        });
        self.ranked_instruments = (0..report.instruments.len()).collect();
        self.ranked_instruments.sort_by(|&a, &b| {
            report.instruments[b]
                .gross_exposure
                .total_cmp(&report.instruments[a].gross_exposure)
        });
        let input = &report.case.input;
        if let Some(unwind) = &report.unwind {
            self.instrument = unwind.instrument.clone();
            self.minimum_percent = 100.0 * unwind.minimum_share;
        } else if let Some(&top) = self.ranked_instruments.first() {
            self.instrument = input.instruments[report.instruments[top].column].id.clone();
            self.minimum_percent = 25.0;
        }
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui, report: &Report) -> Option<Case> {
        ui.separator();
        ui.strong("Check concentrated positions");
        let input = &report.case.input;
        let selected_name = input
            .instruments
            .iter()
            .find(|row| row.id == self.instrument)
            .map_or("Choose an instrument", |row| row.name.as_str());
        egui::ComboBox::from_id_salt("portfolio-instrument")
            .selected_text(selected_name)
            .show_ui(ui, |ui| {
                for row in &report.instruments {
                    let candidate = &input.instruments[row.column];
                    ui.selectable_value(
                        &mut self.instrument,
                        candidate.id.clone(),
                        &candidate.name,
                    );
                }
            });
        ui.horizontal_wrapped(|ui| {
            ui.label("At least");
            ui.add(
                egui::DragValue::new(&mut self.minimum_percent)
                    .range(0.0..=100.0)
                    .speed(0.25)
                    .max_decimals(2)
                    .suffix("%"),
            );
        });
        ui.label(
            RichText::new("Share of each institution’s reported positions in this comparison.")
                .small()
                .color(MUTED),
        );
        ui.add(primary_button("Apply share threshold"))
            .clicked()
            .then(|| {
                let mut case = report.case.clone();
                case.settings.unwind = Some(UnwindRequest {
                    instrument: self.instrument.clone(),
                    minimum_share: self.minimum_percent / 100.0,
                });
                case
            })
    }

    pub(crate) fn workspace(&self, ui: &mut egui::Ui, report: &Report) {
        let input = &report.case.input;
        let unit = format!("{} {}", input.currency, input.scale.label());
        ui.heading("Portfolio overlap");
        ui.label("Compare where institutions hold similar positions and see which exposures are concentrated.");
        ui.label(
            RichText::new(format!(
                "Positions on {} · {}",
                input.observed_on, input.source.name
            ))
            .small()
            .color(MUTED),
        );
        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            ui.group(|ui| {
                ui.label(
                    RichText::new("Gross positions in this view")
                        .small()
                        .color(MUTED),
                );
                ui.strong(format!("{:.2} {unit}", report.system.gross_exposure));
            });
            ui.group(|ui| {
                ui.label(RichText::new("Shared holdings score").small().color(MUTED));
                ui.colored_label(
                    ACCENT,
                    format!("{:.1} / 100", report.system.normalized_crowding * 100.0),
                );
            });
            ui.group(|ui| {
                ui.label(RichText::new("Coverage").small().color(MUTED));
                ui.strong(format!(
                    "{} of {} institutions · {} of {} groups",
                    report.quality.retained_institutions,
                    input.institutions.len(),
                    report.quality.retained_instruments,
                    input.instruments.len()
                ));
            });
        });
        ui.label(
            RichText::new(
                "The score rises when positions are spread more evenly across institutions.",
            )
            .small()
            .color(MUTED),
        );
        if report.quality.missing_positions > 0 {
            ui.label(
                RichText::new(format!(
                    "{} positions were unreported. Open source and exclusions for the coverage details.",
                    report.quality.missing_positions
                ))
                .small()
                .color(MUTED),
            );
        }
        if let Some(check) = &report.unwind {
            let issue = input
                .instruments
                .iter()
                .find(|item| item.id == check.instrument)
                .expect("verified instrument");
            ui.add_space(12.0);
            ui.heading(format!("{} · Concentrated positions", issue.name));
            let holders = match check.holders.len() {
                0 => "No institution holds".into(),
                1 => "One institution holds".into(),
                count => format!("{count} institutions hold"),
            };
            ui.label(format!(
                "{holders} at least {:.1}% of their positions in this group.",
                check.minimum_share * 100.0
            ));
            ui.label(format!(
                "{:.2} {unit} · {:.1}% of the group’s gross amount.",
                check.gross_exposure,
                check.share_of_instrument * 100.0
            ));
            if check.short_exposure > 0.0 {
                ui.label(format!(
                    "Long {:.2} · Short {:.2} {unit}",
                    check.long_exposure, check.short_exposure
                ));
            }
            if !check.holders.is_empty() {
                ui.collapsing("Institutions included in this amount", |ui| {
                    for holder in &check.holders {
                        let name = input
                            .institutions
                            .iter()
                            .find(|entry| entry.id == holder.institution)
                            .map_or(holder.institution.as_str(), |entry| entry.name.as_str());
                        ui.label(format!(
                            "{name} · {:.1}% · {:.2} {unit}",
                            holder.share_of_portfolio * 100.0,
                            holder.position
                        ));
                    }
                });
            }
        }
        ui.add_space(12.0);
        ui.heading("Most similar portfolios");
        ui.label(RichText::new("A score of +100% means the same proportions and directions. −100% means the same proportions in opposite directions. Same side counts only positions held in the same direction.").small().color(MUTED));
        if report.pairs.is_empty() {
            ui.label("A pair needs at least two institutions with usable positions.");
        } else {
            egui::ScrollArea::horizontal()
                .id_salt("portfolio-pair-table")
                .show(ui, |ui| {
                    egui::Grid::new("portfolio-pairs")
                        .num_columns(4)
                        .striped(true)
                        .spacing([15.0, 6.0])
                        .show(ui, |ui| {
                            for text in ["Institutions", "Position mix", "Same names", "Same side"]
                            {
                                ui.strong(text);
                            }
                            ui.end_row();
                            for &index in self.ranked_pairs.iter().take(10) {
                                let pair = &report.pairs[index];
                                ui.label(format!(
                                    "{} / {}",
                                    input.institutions[pair.left].name,
                                    input.institutions[pair.right].name
                                ));
                                ui.label(format!("{:+.1}%", pair.signed_cosine * 100.0));
                                ui.label(format!("{:.1}%", pair.name_overlap * 100.0));
                                ui.label(format!("{:.1}%", pair.same_side_overlap * 100.0));
                                ui.end_row();
                            }
                        });
                });
        }
        if report.pairs.len() > 10 {
            ui.label(
                RichText::new(format!(
                    "Use the pair CSV for all {} comparisons.",
                    report.pairs.len()
                ))
                .small()
                .color(MUTED),
            );
        }
        ui.add_space(9.0);
        ui.collapsing("Position sizes and concentration", |ui| {
            for &index in self.ranked_instruments.iter().take(25) {
                let row = &report.instruments[index];
                ui.label(format!(
                    "{} · {:.2} {unit} · {} holders · equivalent to {:.2} equal holders",
                    input.instruments[row.column].name,
                    row.gross_exposure,
                    row.holders,
                    row.effective_holders
                ));
            }
        });
        ui.collapsing("Source, exclusions, and calculation details", |ui| {
            ui.label(&input.source.scope);
            if let Some(published) = input.source.published_on { ui.label(format!("Source published {published}")); }
            if let Some(url) = &input.source.url { ui.hyperlink_to("Original data", url); }
            if let Some(hash) = &input.source.body_sha256 {
                ui.label("Source file SHA-256");
                ui.monospace(hash);
            }
            ui.label(format!("Unreported positions in the original input · {}", report.quality.missing_positions));
            for (caption, ids, labels) in [
                ("Excluded institutions", &report.quality.excluded_institutions, &input.institutions),
                ("Excluded instruments", &report.quality.excluded_instruments, &input.instruments),
            ] {
                if !ids.is_empty() {
                    let names: Vec<_> = ids.iter().map(|id| labels.iter().find(|entry| entry.id == *id).map_or(id.as_str(), |entry| entry.name.as_str())).collect();
                    ui.label(format!("{caption} · {}", names.join(", ")));
                }
            }
            ui.label("Gross positions count long and short amounts separately. The result uses the positions in the selected reporting scope.");
            ui.label("Calculation SHA-256");
            ui.monospace(&report.input_sha256);
        });
    }
}

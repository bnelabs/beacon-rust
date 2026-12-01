use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use beacon_core::liquidity::weekly::{self, Method};
use beacon_core::liquidity::{
    ExclusionReason, Explanation, Market, MarketResult, PatternReview, Report, Selection, Session,
};
use beacon_core::liquidity::{repo, shock};
use beacon_core::parse_cutoff;
use beacon_core::primary_credit::{ARCHIVE_URL, Archive, Clock};
use chrono::{NaiveDate, TimeDelta, Utc};
use eframe::egui::{self, RichText};

use crate::desktop::{ACCENT, ALERT, MUTED, primary_button};
use crate::{desktop_network, liquidity};

type Progress = Arc<Mutex<Option<(usize, usize, String)>>>;

pub(crate) struct Panel {
    from: String,
    through: String,
    us: bool,
    euro_area: bool,
    united_kingdom: bool,
    include_us_repo_balances: bool,
    day: String,
    view: View,
    report: Option<Arc<Report>>,
    explanation: Option<Explanation>,
    shock: ShockPanel,
    weekly_review: Option<Arc<weekly::Report>>,
    weekly_date: String,
    pub(crate) pending: Option<Box<liquidity::Collection>>,
    credit: Arc<Archive>,
    credit_cutoff: String,
    credit_local: bool,
    credit_dates: String,
    pub(crate) progress: Progress,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    Daily,
    Pattern,
    Isolation,
    RepoBalances,
}

impl View {
    fn latest(self, market: &MarketResult) -> Option<NaiveDate> {
        match self {
            Self::Daily => market.sessions.last().map(|score| score.day),
            Self::Pattern => market
                .patterns
                .as_ref()?
                .scores
                .last()
                .map(|score| score.day()),
            Self::Isolation => market
                .isolation
                .as_ref()?
                .scores
                .last()
                .map(|score| score.day),
            Self::RepoBalances => market
                .repo_comparison
                .as_ref()?
                .scores
                .last()
                .map(repo::Score::day),
        }
    }

    fn alert(self, market: &MarketResult, date: NaiveDate) -> Option<bool> {
        match self {
            Self::Daily => day(market, date).map(|score| score.alert),
            Self::Pattern => market.patterns.as_ref()?.on(date).map(|score| score.alert),
            Self::Isolation => market.isolation.as_ref()?.on(date).map(|score| score.alert),
            Self::RepoBalances => market
                .repo_comparison
                .as_ref()?
                .on(date)
                .map(|score| score.with_repo_balances_alert),
        }
    }
}

pub(crate) enum Action {
    Collect(Selection, bool),
    TrainAvailable,
    Open(PathBuf),
    Export(Arc<Report>, PathBuf),
    Explain(Arc<Report>, Market, NaiveDate),
    TestShock(Arc<Report>, shock::Settings),
    ExportShock(Box<shock::Report>, PathBuf),
    CompareWeekly(Arc<Report>, Arc<Archive>),
    OpenWeekly(PathBuf),
    ExportWeekly(Arc<weekly::Report>, PathBuf),
    SampleCredit(Arc<Archive>),
    CollectCredit(Arc<Archive>, Vec<NaiveDate>),
    ImportCredit(Arc<Archive>, Vec<PathBuf>),
    OpenCredit(PathBuf),
    ExportCredit(Arc<Archive>, PathBuf),
}

impl Default for Panel {
    fn default() -> Self {
        Self {
            from: "2018-04-03".into(),
            through: liquidity::yesterday().to_string(),
            us: true,
            euro_area: true,
            united_kingdom: false,
            include_us_repo_balances: false,
            day: String::new(),
            view: View::Daily,
            report: None,
            explanation: None,
            shock: ShockPanel::default(),
            weekly_review: None,
            weekly_date: String::new(),
            pending: None,
            credit: Arc::default(),
            credit_cutoff: Utc::now().date_naive().to_string(),
            credit_local: false,
            credit_dates: String::new(),
            progress: Arc::default(),
        }
    }
}

fn name(market: Market) -> &'static str {
    match market {
        Market::Us => "United States",
        Market::EuroArea => "Euro area",
        Market::UnitedKingdom => "United Kingdom",
    }
}

fn position(market: Market) -> [f32; 2] {
    match market {
        Market::Us => [-99.0, 40.0],
        Market::EuroArea => [11.0, 49.0],
        Market::UnitedKingdom => [-2.5, 54.0],
    }
}

fn day(market: &MarketResult, date: NaiveDate) -> Option<&Session> {
    market
        .sessions
        .binary_search_by_key(&date, |session| session.day)
        .ok()
        .map(|index| &market.sessions[index])
}

fn weekly_method(method: Method) -> &'static str {
    match method {
        Method::RepoRate => "Repo-rate rule",
        Method::FedBorrowing => "Fed borrowing rule",
        Method::FundingMarkets => "Funding markets",
        Method::JointFunding => "Markets and Fed borrowing",
    }
}

impl Panel {
    pub(crate) fn select_repo_comparison(&mut self) {
        self.us = true;
        self.include_us_repo_balances = true;
    }

    pub(crate) fn show_report(&mut self, report: Arc<Report>) {
        self.view = if report
            .markets
            .iter()
            .any(|market| market.repo_comparison.is_some())
        {
            View::RepoBalances
        } else if report
            .markets
            .iter()
            .any(|market| market.isolation.is_some())
        {
            View::Isolation
        } else {
            View::Daily
        };
        let selection = &report.input.selection;
        let (markets, include_repo) = report.input.requested_coverage.as_ref().map_or(
            (&selection.markets, report.input.repo_balances.is_some()),
            |scope| (&scope.markets, scope.include_us_repo_balances),
        );
        self.from = selection.from.to_string();
        self.through = selection.through.to_string();
        self.us = markets.contains(&Market::Us);
        self.euro_area = markets.contains(&Market::EuroArea);
        self.united_kingdom = markets.contains(&Market::UnitedKingdom);
        self.include_us_repo_balances = include_repo;
        if report.input.requested_coverage.is_none() {
            self.pending = None;
        }
        self.day = report
            .markets
            .iter()
            .filter_map(|market| self.view.latest(market))
            .max()
            .unwrap_or(report.input.selection.through)
            .to_string();
        self.report = Some(report);
        self.explanation = None;
        self.shock.result = None;
    }

    pub(crate) fn show_explanation(&mut self, explanation: Explanation) {
        self.explanation = Some(explanation);
    }

    pub(crate) fn show_shock(&mut self, result: shock::Report) {
        self.shock.result = Some(result);
        self.shock.on_map = true;
    }

    pub(crate) fn show_credit(&mut self, archive: Arc<Archive>) {
        self.credit_cutoff = Utc::now().date_naive().to_string();
        self.credit = archive;
    }

    pub(crate) fn show_weekly(&mut self, report: Arc<weekly::Report>) {
        self.weekly_date = report
            .weeks
            .last()
            .map(|week| week.wednesday.to_string())
            .unwrap_or_default();
        self.weekly_review = Some(report);
    }

    pub(crate) fn sidebar(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.heading("Funding data");
        ui.checkbox(&mut self.us, "United States");
        ui.checkbox(&mut self.euro_area, "Euro area");
        ui.checkbox(&mut self.united_kingdom, "United Kingdom");
        ui.add_enabled(self.us, egui::Checkbox::new(
            &mut self.include_us_repo_balances,
            "Compare with US repo balances",
        )).on_hover_text("Check whether official balances outstanding help the US model spot unusual funding patterns.");
        ui.add_space(7.0);
        ui.label("Collect from");
        ui.add(egui::TextEdit::singleline(&mut self.from).hint_text("YYYY-MM-DD"));
        ui.label("Collect through");
        ui.add(egui::TextEdit::singleline(&mut self.through).hint_text("YYYY-MM-DD"));
        ui.label(
            RichText::new(
                "Allow about 16 months of earlier data to learn typical funding activity.",
            )
            .small()
            .color(MUTED),
        );
        ui.add_space(5.0);
        let selection = self.selection();
        let include_repo = self.us && self.include_us_repo_balances;
        let pending = self.pending.as_ref().filter(|pending| {
            selection
                .as_ref()
                .is_some_and(|selection| pending.matches(selection, include_repo))
        });
        let label = if pending.is_some() {
            "Retry missing data"
        } else {
            "Train liquidity models"
        };
        if ui
            .add_enabled(selection.is_some(), primary_button(label))
            .clicked()
            && let Some(selection) = selection
        {
            return Some(Action::Collect(selection, include_repo));
        }
        if let Some(pending) = pending {
            let ready = pending.available_markets();
            if !ready.is_empty() {
                ui.label(format!(
                    "Ready to train · {}",
                    ready.into_iter().map(name).collect::<Vec<_>>().join(", ")
                ));
                if ui.button("Train available markets").clicked() {
                    return Some(Action::TrainAvailable);
                }
            }
            ui.collapsing("Source issues", |ui| {
                for issue in &pending.issues {
                    ui.label(issue);
                }
            });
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
            if done < total {
                ui.add(
                    egui::ProgressBar::new(*done as f32 / *total as f32)
                        .text(format!("{done} of {total} batches")),
                );
                ui.label(label);
            } else {
                ui.horizontal_wrapped(|ui| {
                    ui.spinner();
                    ui.label(label);
                });
            }
        }
        None
    }

    fn selection(&self) -> Option<Selection> {
        let from: NaiveDate = self.from.trim().parse().ok()?;
        let through: NaiveDate = self.through.trim().parse().ok()?;
        let markets = [
            self.us.then_some(Market::Us),
            self.euro_area.then_some(Market::EuroArea),
            self.united_kingdom.then_some(Market::UnitedKingdom),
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
        ui.label("Fit decision trees to several funding signals across three trading sessions. See what the forest flags on later dates and how it responds to a funding shock.");
        if let Some(action) = ui
            .collapsing("Fed borrowing archive", |ui| self.credit_panel(ui))
            .body_returned
            .flatten()
        {
            return Some(action);
        }
        if let Some(action) = ui
            .collapsing("Weekly US funding comparison", |ui| self.weekly_panel(ui))
            .body_returned
            .flatten()
        {
            return Some(action);
        }
        let Some(report) = &self.report else {
            ui.add_space(12.0);
            ui.label("Choose markets and a date range. BEACON checks official data from the New York Fed, European Central Bank and Bank of England, then fits the models on this Mac.");
            ui.label("Open a saved report to inspect results offline.");
            return None;
        };
        ui.add_space(9.0);
        if let Some(requested) = &report.input.requested_coverage {
            ui.label(
                RichText::new(format!(
                    "Requested markets · {}",
                    requested
                        .markets
                        .iter()
                        .copied()
                        .map(name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .color(MUTED),
            );
            ui.label(
                RichText::new(format!(
                    "Used in this report · {}",
                    report
                        .input
                        .selection
                        .markets
                        .iter()
                        .copied()
                        .map(name)
                        .collect::<Vec<_>>()
                        .join(", ")
                ))
                .color(MUTED),
            );
            if requested.include_us_repo_balances && report.input.repo_balances.is_none() {
                ui.label(
                    RichText::new("The requested US repo balance comparison was unavailable.")
                        .color(MUTED),
                );
            }
        }
        let repo_comparison = report
            .markets
            .iter()
            .find_map(|market| market.repo_comparison.as_ref());
        ui.label(
            RichText::new(format!(
                "{} checked source fields in {} batches",
                report
                    .markets
                    .iter()
                    .map(|market| market.source_fields)
                    .sum::<usize>(),
                report.input.batches.len()
            ))
            .strong(),
        );
        for market in &report.markets {
            if let Some(forest) = &market.isolation {
                ui.label(format!(
                    "{} · {} signals over three sessions · {} fits with {} trees each · {} later sessions scored",
                    name(market.market),
                    market.features.len(),
                    forest.alert_levels.len(),
                    forest.trees,
                    forest.scores.len()
                ));
                if forest.scores.is_empty() {
                    ui.colored_label(MUTED, "No forest scores. Start earlier or check for missing funding signals in the data coverage below.");
                }
            } else {
                ui.label(format!(
                    "{} · {} signals · {} later sessions scored by single-session matching",
                    name(market.market),
                    market.features.len(),
                    market.sessions.len()
                ));
            }
        }
        if report
            .input
            .selection
            .markets
            .contains(&Market::UnitedKingdom)
        {
            ui.label(RichText::new("The UK view covers unsecured sterling overnight funding. The dates refer to London trading sessions. The free database publishes the rate by 10 a.m. on the second business day after trading.").small().color(MUTED));
        }
        let daily_scores = report
            .markets
            .iter()
            .any(|market| !market.sessions.is_empty());
        let pattern_scores = report.markets.iter().any(|market| {
            market
                .patterns
                .as_ref()
                .is_some_and(|review| !review.scores.is_empty())
        });
        let forest_review = report
            .markets
            .iter()
            .any(|market| market.isolation.is_some());
        if [
            daily_scores,
            pattern_scores,
            forest_review,
            repo_comparison.is_some(),
        ]
        .into_iter()
        .filter(|available| *available)
        .count()
            > 1
        {
            ui.horizontal_wrapped(|ui| {
                if daily_scores {
                    ui.selectable_value(&mut self.view, View::Daily, "Single session");
                }
                if pattern_scores {
                    ui.selectable_value(&mut self.view, View::Pattern, "Three-session matching");
                }
                if forest_review {
                    ui.selectable_value(&mut self.view, View::Isolation, "Isolation forest");
                }
                if repo_comparison.is_some() {
                    ui.selectable_value(
                        &mut self.view,
                        View::RepoBalances,
                        "Forest with US repo balances",
                    );
                }
            });
        }
        if self.view == View::Isolation {
            ui.label(RichText::new("Research model · Earlier patterns train the trees. A separate period sets the alert level before later sessions are scored.").small().color(MUTED));
        }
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
                    .filter_map(|market| self.view.latest(market))
                    .max()
            {
                self.day = latest.to_string();
            }
        });
        if let Ok(date) = self.day.trim().parse::<NaiveDate>() {
            if self.view == View::Isolation
                && let Some(action) = self.shock.show(ui, report, date)
            {
                return Some(action);
            }
            let mapped = self.shock.mapped(report, date, self.view);
            desktop_network::funding_map(
                ui,
                report
                    .markets
                    .iter()
                    .filter(|market| self.view != View::RepoBalances || market.market == Market::Us)
                    .map(|market| {
                        (
                            name(market.market),
                            position(market.market),
                            mapped
                                .filter(|result| result.settings.market == market.market)
                                .map(|result| result.combined.alert)
                                .or_else(|| self.view.alert(market, date)),
                            market.market == Market::UnitedKingdom,
                        )
                    }),
            );
            if let Some(result) = mapped {
                ui.label(format!(
                    "Map shows the combined test for {}.",
                    name(result.settings.market)
                ));
            }
            ui.label(
                RichText::new("Red · Unusual     Green · Within range     Outline · No score")
                    .small()
                    .color(MUTED),
            );
            for market in &report.markets {
                if self.view == View::RepoBalances {
                    if let Some(comparison) = &market.repo_comparison {
                        ui.group(|ui| repo_result(ui, comparison, date));
                    }
                    continue;
                }
                if self.view != View::Daily {
                    ui.group(|ui| {
                        ui.strong(name(market.market));
                        if self.view == View::Isolation {
                            isolation_result(ui, market, date);
                        } else {
                            pattern_result(ui, market.patterns.as_ref(), date);
                        }
                    });
                    continue;
                }
                let explain = ui.group(|ui| {
                    market_result(ui, market, date);
                    if let Some(detail) = self.explanation.as_ref().filter(|detail| detail.market == market.market && detail.day == date) {
                        ui.label(format!("Matched {} funding signals against earlier trading sessions. An exact match has distance 0.", detail.signal_count));
                        for neighbor in &detail.neighbors {
                            ui.label(format!("{} · distance {:.4}", neighbor.day, neighbor.distance));
                        }
                        false
                    } else {
                        day(market, date).is_some() && ui.button("Show closest earlier sessions").clicked()
                    }
                }).inner;
                if explain {
                    return Some(Action::Explain(Arc::clone(report), market.market, date));
                }
            }
        } else {
            ui.colored_label(MUTED, "Enter a trading date in YYYY-MM-DD format.");
        }
        if self.view == View::RepoBalances
            && let Some(comparison) = repo_comparison
        {
            repo_review(ui, comparison, &mut self.day);
            ui.collapsing("Source receipts and checksums", |ui| {
                ui.monospace(&report.input_sha256);
                for source in &comparison.sources {
                    ui.strong(source.feed.contract().title);
                    ui.label(format!(
                        "{} positions · {} unavailable · received {}",
                        source.positions, source.unavailable, source.retrieved_at
                    ));
                    ui.monospace(&source.response_sha256);
                }
            });
            return None;
        }
        ui.add_space(9.0);
        ui.heading("Historical checks");
        ui.label(
            "Scored dates around documented stress and a comparison period outside those episodes.",
        );
        for episode in &report.episodes {
            let market = report
                .markets
                .iter()
                .find(|market| market.market == episode.market);
            let pattern = if self.view != View::Daily {
                market.and_then(|market| market.patterns.as_ref())
            } else {
                None
            };
            let dates = episode.from..=episode.through;
            let counts = pattern.map(|review| review.count(dates.clone()));
            let forest = market
                .filter(|_| self.view == View::Isolation)
                .and_then(|market| market.isolation_counts(dates.clone()));
            let (alerts, scored, first) = if let Some(counts) = &forest {
                (
                    counts.forest_alerts,
                    counts.scored,
                    counts.first_forest_alert,
                )
            } else {
                counts.as_ref().map_or(
                    (episode.alerts, episode.sessions, episode.first_alert),
                    |counts| {
                        (
                            counts.pattern_alerts,
                            counts.scored,
                            counts.first_pattern_alert,
                        )
                    },
                )
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} · {}", episode.name, name(episode.market)));
                if scored > 0 {
                    if ui.button(format!("{alerts} of {scored} flagged")).clicked() {
                        let first_scored = if let Some(review) = pattern {
                            review
                                .scores
                                .iter()
                                .map(|score| score.day())
                                .find(|day| dates.contains(day))
                        } else {
                            market.and_then(|market| {
                                market
                                    .sessions
                                    .iter()
                                    .map(|session| session.day)
                                    .find(|day| dates.contains(day))
                            })
                        };
                        if let Some(date) = first.or(first_scored) {
                            self.day = date.to_string();
                        }
                    }
                    if let Some(counts) = &forest {
                        ui.label(format!(
                            "Same dates · {} three-session matching flags · {} single-session matching flags",
                            counts.pattern_alerts, counts.single_session_alerts
                        ));
                    } else if let Some(counts) = &counts {
                        ui.label(format!(
                            "Single session on the same dates · {} flagged",
                            counts.single_day_alerts
                        ));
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
            ui.label("Open a scored date to see the earlier patterns used to train its forest and set its alert level. Historical data can include later revisions.");
            ui.monospace(&report.recipe);
            ui.label("Input SHA-256");
            ui.monospace(&report.input_sha256);
            if report.input.selection.markets.contains(&Market::UnitedKingdom) {
                ui.label(beacon_core::liquidity::SONIA_ATTRIBUTION);
                ui.label("The Bank of England owns the registered Bank of England and SONIA trade marks.");
                ui.hyperlink_to("Bank of England source terms", "https://www.bankofengland.co.uk/legal#bank-of-england-database");
            }
            for market in &report.markets {
                ui.label(format!("{} · {} source fields · {} unavailable fields · {} excluded dates · {} scored", name(market.market),
                    market.source_fields, market.withheld_fields, market.excluded.len(), market.sessions.len()));
                if let Some(counts) = market.isolation_counts(report.input.selection.from..=report.input.selection.through) {
                    ui.label(format!("{} matched dates · {} forest flags · {} three-session matching flags · {} single-session matching flags", counts.scored, counts.forest_alerts, counts.pattern_alerts, counts.single_session_alerts));
                } else if let Some(review) = &market.patterns {
                    let counts = review.count(report.input.selection.from..=report.input.selection.through);
                    ui.label(format!("{} dates scored by both methods · {} three-session alerts · {} single-session alerts", counts.scored, counts.pattern_alerts, counts.single_day_alerts));
                }
            }
            ui.label("The exported report includes fitting windows, source receipts, and the comparisons.");
        });
        None
    }

    fn weekly_panel(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label("Compare four ways of detecting unusual US funding weeks. Each check uses earlier weeks and the Fed balances available by that date.");
        ui.label("Collect US funding data or open a funding report. Add the historical Fed releases in the archive panel. Allow at least 18 months of earlier weeks.");
        let selected = self.report.as_ref().filter(|report| {
            report.input.selection.markets.contains(&Market::Us) && !self.credit.releases.is_empty()
        });
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(
                    selected.is_some(),
                    egui::Button::new("Compare weekly methods"),
                )
                .clicked()
                && let Some(funding) = selected
            {
                action = Some(Action::CompareWeekly(
                    Arc::clone(funding),
                    Arc::clone(&self.credit),
                ));
            }
            if ui.button("Open weekly report…").clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Weekly report (JSON)", &["json"])
                    .pick_file()
            {
                action = Some(Action::OpenWeekly(file));
            }
        });
        if action.is_some() {
            return action;
        }
        let report = self.weekly_review.as_ref()?;
        ui.label(format!(
            "{} weeks scored · {} weeks unavailable",
            report.weeks.len(),
            report.unavailable.len()
        ));
        if ui.button("Export weekly report…").clicked()
            && let Some(file) = rfd::FileDialog::new()
                .add_filter("Weekly report (JSON)", &["json"])
                .set_file_name("BEACON-weekly-funding.json")
                .save_file()
        {
            return Some(Action::ExportWeekly(Arc::clone(report), file));
        }
        for period in report
            .periods
            .iter()
            .chain(&report.episodes)
            .filter(|window| window.eligible > 0)
        {
            ui.collapsing(
                format!(
                    "{} · {} of {} weeks scored",
                    period.label, period.scored, period.eligible
                ),
                |ui| {
                    for method in &period.methods {
                        let text = format!(
                            "{} · {} weeks flagged",
                            weekly_method(method.method),
                            method.weeks_alerted
                        );
                        if let Some(first) = method.first_alert {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(&text);
                                if ui
                                    .button(format!("First flag {}", first.date_naive()))
                                    .clicked()
                                    && let Some(found) =
                                        report.weeks.iter().find(|week| week.checked_at == first)
                                {
                                    self.weekly_date = found.wednesday.to_string();
                                }
                            });
                        } else {
                            ui.label(text);
                        }
                    }
                    if let Some(source) = &period.source {
                        ui.hyperlink_to("Published review", source);
                    }
                },
            );
        }
        if !report.weeks.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Week ending Wednesday");
                ui.add(egui::TextEdit::singleline(&mut self.weekly_date).desired_width(110.0));
            });
            if let Ok(day) = self.weekly_date.parse::<NaiveDate>()
                && let Some(week) = report.weeks.iter().find(|week| week.wednesday == day)
            {
                ui.label(format!(
                    "Checked {} · {} complete trading days",
                    week.checked_at,
                    week.market_days.len()
                ));
                ui.label(format!(
                    "Fed borrowing changed by {:+} million US dollars. Public by {}.",
                    week.borrowing.week_change_usd_millions, week.borrowing.public_by
                ));
                let joint = week
                    .scores
                    .iter()
                    .find(|score| score.method == Method::JointFunding);
                desktop_network::funding_map(
                    ui,
                    std::iter::once((
                        name(Market::Us),
                        position(Market::Us),
                        joint.map(|score| score.alert),
                        false,
                    )),
                );
                for score in &week.scores {
                    ui.label(format!(
                        "{} · {} · {:.3} with alert above {:.3}",
                        weekly_method(score.method),
                        if score.alert {
                            "Flagged"
                        } else {
                            "Within range"
                        },
                        score.score,
                        score.alert_above
                    ));
                }
                ui.collapsing("Inputs and earlier dates", |ui| {
                    ui.label(format!(
                        "Fitting {} to {} · Setting alert level {} to {}",
                        week.training_from,
                        week.training_through,
                        week.calibration_from,
                        week.calibration_through
                    ));
                    for (feature, value) in report.features.iter().zip(&week.values) {
                        ui.label(format!("{} · {:.4} {}", feature.label, value, feature.unit));
                    }
                });
            } else {
                ui.label("No scored week matches that date.");
            }
        }
        None
    }

    fn credit_panel(&mut self, ui: &mut egui::Ui) -> Option<Action> {
        ui.label("See how much banks borrowed through the Fed’s primary credit program and when the Wednesday balance was released.");
        ui.hyperlink_to("Browse Federal Reserve releases", ARCHIVE_URL);
        ui.hyperlink_to("Download 2018–2026 Fed borrowing history", "https://raw.githubusercontent.com/bnelabs/beacon-rust/main/fixtures/primary-credit/fed-2018-2026.json");
        let mut action = None;
        ui.horizontal_wrapped(|ui| {
            if ui.button("Add March 2023 releases").clicked() {
                action = Some(Action::SampleCredit(Arc::clone(&self.credit)));
            }
            if ui.button("Import dated HTML…").clicked()
                && let Some(files) = rfd::FileDialog::new()
                    .add_filter("Fed release HTML", &["html", "htm"])
                    .pick_files()
            {
                action = Some(Action::ImportCredit(Arc::clone(&self.credit), files));
            }
            if ui.button("Open archive…").clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Fed archive (JSON)", &["json"])
                    .pick_file()
            {
                action = Some(Action::OpenCredit(file));
            }
            if ui
                .add_enabled(
                    !self.credit.releases.is_empty(),
                    egui::Button::new("Save archive…"),
                )
                .clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Fed archive (JSON)", &["json"])
                    .set_file_name("BEACON-Fed-borrowing.json")
                    .save_file()
            {
                action = Some(Action::ExportCredit(Arc::clone(&self.credit), file));
            }
        });
        ui.collapsing("Collect more release dates", |ui| {
            ui.label("Enter published dates from the Fed’s release calendar, separated by commas.");
            ui.horizontal_wrapped(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.credit_dates)
                        .hint_text("2023-03-09, 2023-03-16"),
                );
                let dates = self
                    .credit_dates
                    .split(',')
                    .map(|date| date.trim().parse::<NaiveDate>())
                    .collect::<Result<Vec<_>, _>>();
                if ui
                    .add_enabled(dates.is_ok(), egui::Button::new("Collect from the Fed"))
                    .clicked()
                    && let Ok(dates) = dates
                {
                    action = Some(Action::CollectCredit(Arc::clone(&self.credit), dates));
                }
            });
        });
        if self.credit.releases.is_empty() || action.is_some() {
            return action;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("As of (UTC)");
            ui.add(
                egui::TextEdit::singleline(&mut self.credit_cutoff)
                    .hint_text("YYYY-MM-DD or UTC timestamp")
                    .desired_width(190.0),
            );
            ui.checkbox(&mut self.credit_local, "Use archive receipt times");
        });
        if let Some(instant) = self
            .credit
            .releases
            .iter()
            .find(|release| release.released_on.to_string() == "2023-03-16")
            .and_then(|release| release.published_at)
        {
            ui.horizontal_wrapped(|ui| {
                for (label, cutoff) in [
                    (
                        "Just before the March 16 release",
                        instant - TimeDelta::seconds(1),
                    ),
                    ("At the March 16 release", instant),
                ] {
                    if ui.button(label).clicked() {
                        self.credit_local = false;
                        self.credit_cutoff =
                            cutoff.to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
                    }
                }
            });
        }
        let clock = if self.credit_local {
            Clock::Local
        } else {
            Clock::Public
        };
        match parse_cutoff(&self.credit_cutoff).and_then(|cutoff| self.credit.as_of(cutoff, clock))
        {
            Ok(view) if !view.releases.is_empty() => {
                let latest = &view.releases[0];
                let release = latest.release;
                ui.strong(format!(
                    "USD {} million on Wednesday, {}",
                    release.usd_millions, release.observed_on
                ));
                if let Some(change) = view.weekly_change_usd_millions {
                    ui.label(format!(
                        "Change from the prior Wednesday · {change:+} million US dollars"
                    ));
                }
                if let Some(published) = release.published_at {
                    ui.label(format!("Published {}", published));
                } else {
                    let basis = if release.clock_note.is_some() {
                        "The printed release clock is uncertain."
                    } else {
                        "The release gives a date only."
                    };
                    ui.label(format!(
                        "Release dated {}. {basis} Counted as public by {}.",
                        release.released_on, latest.public_by
                    ));
                }
                ui.hyperlink_to("View the original release", &latest.source_url);
                ui.collapsing(
                    format!("{} visible releases and checksums", view.releases.len()),
                    |ui| {
                        for row in view.releases.iter().take(12) {
                            ui.label(format!(
                                "{} · USD {} million · Received {}",
                                row.release.observed_on,
                                row.release.usd_millions,
                                row.release.retrieved_at
                            ));
                        }
                        ui.label(format!("Archive SHA-256 {}", view.input_sha256));
                    },
                );
            }
            Ok(_) => {
                ui.label("No releases in this archive were available by that time.");
            }
            Err(error) => {
                ui.colored_label(ALERT, error.to_string());
            }
        }
        None
    }
}

struct ShockPanel {
    market: Market,
    widening_bps: f64,
    volume_drop_percent: f64,
    duration: shock::Duration,
    result: Option<shock::Report>,
    on_map: bool,
}

impl Default for ShockPanel {
    fn default() -> Self {
        Self {
            market: Market::Us,
            widening_bps: 25.0,
            volume_drop_percent: 30.0,
            duration: shock::Duration::LastSession,
            result: None,
            on_map: false,
        }
    }
}

impl ShockPanel {
    fn settings(&self, day: NaiveDate) -> shock::Settings {
        shock::Settings {
            market: self.market,
            day,
            widening_bps: self.widening_bps,
            volume_drop_percent: self.volume_drop_percent,
            duration: self.duration,
        }
    }

    fn current(&self, report: &Report, day: NaiveDate) -> Option<&shock::Report> {
        self.result.as_ref().filter(|result| {
            result.settings == self.settings(day) && result.input_sha256 == report.input_sha256
        })
    }

    fn mapped(&self, report: &Report, day: NaiveDate, view: View) -> Option<&shock::Report> {
        (view == View::Isolation && self.on_map)
            .then(|| self.current(report, day))
            .flatten()
    }

    fn show(&mut self, ui: &mut egui::Ui, report: &Arc<Report>, day: NaiveDate) -> Option<Action> {
        let markets: Vec<_> = report
            .markets
            .iter()
            .filter(|market| {
                market
                    .isolation
                    .as_ref()
                    .is_some_and(|forest| forest.on(day).is_some())
            })
            .map(|market| market.market)
            .collect();
        let first = *markets.first()?;
        if !markets.contains(&self.market) {
            self.market = first;
        }
        ui.collapsing("Test a funding shock", |ui| {
            ui.label("Change the borrowing premium and trading volume on the selected date. Compare the observed score, each change alone and both together. The earlier model and its alert level stay fixed.");
            egui::ComboBox::from_label("Market").selected_text(name(self.market)).show_ui(ui, |ui| {
                for market in markets {
                    ui.selectable_value(&mut self.market, market, name(market));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Borrowing premium increase (basis points)");
                ui.add(egui::DragValue::new(&mut self.widening_bps).range(0.0..=1_000.0).suffix(" bp"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.label("Trading volume reduction (%)");
                ui.add(egui::DragValue::new(&mut self.volume_drop_percent).range(0.0..=100.0).suffix("%"));
            });
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.duration, shock::Duration::LastSession, "Selected session");
                ui.selectable_value(&mut self.duration, shock::Duration::AllThree, "All three sessions");
            });
            if ui.button("Calculate shock response").clicked() {
                return Some(Action::TestShock(Arc::clone(report), self.settings(day)));
            }
            if let Some(result) = self.current(report, day) {
                ui.label(format!("Unusual above {:.4}", result.alert_above));
                for (label, reading) in [
                    ("Observed", result.observed),
                    ("Higher premium", result.rates_only),
                    ("Lower volume", result.volume_only),
                    ("Both changes", result.combined),
                ] {
                    ui.label(format!("{label} · {:.4} · {}", reading.score,
                        if reading.alert { "Unusual" } else { "Within range" }));
                }
                ui.label(RichText::new(format!("The fit used data through {}. The alert level used data through {}.",
                    result.training_through, result.calibration_through)).small().color(MUTED));
                if ui.button("Export shock check…").clicked()
                    && let Some(path) = rfd::FileDialog::new()
                        .add_filter("Shock check (JSON)", &["json"])
                        .set_file_name("BEACON-funding-shock.json")
                        .save_file()
                {
                    return Some(Action::ExportShock(Box::new(result.clone()), path));
                }
                ui.checkbox(&mut self.on_map, "Show both changes on the map");
            }
            ui.label(RichText::new("This is a test of the model’s response to changed inputs. The observed readings stay in the report.").small().color(MUTED));
            None
        }).body_returned.flatten()
    }
}

fn repo_result(ui: &mut egui::Ui, comparison: &repo::Comparison, date: NaiveDate) {
    ui.strong("United States");
    let Some(score) = comparison.on(date) else {
        ui.colored_label(MUTED, "No matched score. This check needs three complete sessions, both balances and enough earlier history.");
        return;
    };
    let fit = &comparison.fits[score.fit];
    for (label, alert, score, level) in [
        (
            "With repo balances",
            score.with_repo_balances_alert,
            score.with_repo_balances_score,
            fit.with_repo_balances_alert_above,
        ),
        (
            "Rates and trading only",
            score.rates_and_trades_alert,
            score.rates_and_trades_score,
            fit.rates_and_trades_alert_above,
        ),
    ] {
        ui.horizontal_wrapped(|ui| {
            ui.colored_label(
                if alert { ALERT } else { ACCENT },
                if alert { "Unusual" } else { "Within range" },
            );
            ui.label(format!(
                "{label} · score {score:.4} · alert above {level:.4}"
            ));
        });
    }
    let [first, second, last] = score.days;
    ui.label(format!("Both forests scored {first}, {second} and {last}."));
    ui.collapsing("Signals behind this score", |ui| {
        ui.label("Hold one signal at its earlier typical level across all three days and recalculate the score.");
        for (feature, effect) in comparison.features.iter().zip(&score.signal_effects) {
            ui.label(format!("{} · score changes by {:+.4}", feature.label, -effect));
        }
    });
    ui.collapsing("How this score was checked", |ui| {
        ui.label(format!(
            "Trained on {} shared windows from {} to {}.",
            fit.training_windows, fit.training_from, fit.training_through
        ));
        ui.label(format!(
            "Set alert levels on {} shared windows from {} to {}.",
            fit.calibration_windows, fit.calibration_from, fit.calibration_through
        ));
    });
}

fn repo_review(ui: &mut egui::Ui, comparison: &repo::Comparison, selected_day: &mut String) {
    ui.add_space(9.0);
    ui.heading("US repo balance comparison");
    ui.label(format!(
        "{} signals · {} forest fits · {} later sessions compared",
        comparison.features.len(),
        comparison.fits.len(),
        comparison.scores.len()
    ));
    ui.label("Research using the published history. The two versions fit and score the same dates after the data are available.");
    ui.label(format!(
        "{} eligible sessions matched. {} lacked balances on the current or prior session.",
        comparison.matched_sessions, comparison.sessions_missing_balances
    ));
    for window in &comparison.review_windows {
        ui.horizontal_wrapped(|ui| {
            ui.label(&window.name);
            if let Some(day) = window
                .first_with_repo_balances_flag
                .or(window.first_rates_and_trades_flag)
            {
                if ui
                    .button(format!(
                        "{} of {} flagged with balances",
                        window.with_repo_balances_flags, window.compared
                    ))
                    .clicked()
                {
                    *selected_day = day.to_string();
                }
            } else {
                ui.label(format!("{} sessions compared", window.compared));
            }
            ui.label(format!(
                "{} flags using rates and trading only",
                window.rates_and_trades_flags
            ));
        });
    }
}

fn isolation_result(ui: &mut egui::Ui, market: &MarketResult, date: NaiveDate) {
    let selected = market.isolation.as_ref().and_then(|forest| {
        let score = forest.on(date)?;
        let patterns = market.patterns.as_ref()?;
        Some((forest, score, patterns.on(date)?, &patterns.fits[score.fit]))
    });
    let Some((forest, score, pattern, fit)) = selected else {
        ui.colored_label(
            MUTED,
            "No forest score. This check needs three complete sessions and enough history.",
        );
        return;
    };
    ui.colored_label(
        if score.alert { ALERT } else { ACCENT },
        if score.alert {
            "Unusual"
        } else {
            "Within range"
        },
    );
    ui.label(format!(
        "Unusualness score {:.4} · alert above {:.4}",
        score.score, forest.alert_levels[score.fit]
    ));
    let [first, second, last] = pattern.days;
    ui.label(format!("Sessions used · {first}, {second}, {last}"));
    ui.collapsing("Signals behind this score", |ui| {
        ui.label("Each row shows how the score would change if that signal stayed at its earlier typical level for all three sessions.");
        for (feature, effect) in market.features.iter().zip(&score.signal_effects) {
            ui.label(format!("{} · score would change by {:+.4}", feature.label, -effect));
        }
    });
    ui.collapsing("How this score was checked", |ui| {
        ui.label(format!(
            "{} trees · {} samples per tree",
            forest.trees, forest.patterns_per_tree
        ));
        ui.label(format!(
            "Fitted on {} patterns from {} to {}",
            fit.training_patterns, fit.training_from, fit.training_through
        ));
        ui.label(format!(
            "Set the alert level on {} patterns from {} to {}",
            fit.calibration_patterns, fit.calibration_from, fit.calibration_through
        ));
        ui.label(if pattern.alert {
            "Three-session matching also flagged this date."
        } else {
            "Three-session matching stayed within its alert level."
        });
        ui.label(if pattern.single_day_alert {
            "Single-session matching also flagged this date."
        } else {
            "Single-session matching stayed within its alert level."
        });
    });
}

fn pattern_result(ui: &mut egui::Ui, review: Option<&PatternReview>, date: NaiveDate) {
    let Some((review, score)) =
        review.and_then(|review| review.on(date).map(|score| (review, score)))
    else {
        ui.colored_label(MUTED, "No pattern score. This check needs three complete sessions and enough earlier matching data.");
        return;
    };
    ui.colored_label(
        if score.alert { ALERT } else { ACCENT },
        if score.alert {
            "Unusual"
        } else {
            "Within range"
        },
    );
    let [first, second, last] = score.days;
    ui.label(format!("Sessions used · {first}, {second}, {last}"));
    ui.label(if score.single_day_alert {
        "The single-session comparison flagged this date."
    } else {
        "The single-session comparison placed this date within range."
    });
    let fit = &review.fits[score.fit];
    ui.collapsing("Scores and earlier fitting windows", |ui| {
        ui.label(format!(
            "Three sessions · {:.4} · Alert above {:.4}",
            score.score, fit.alert_above
        ));
        ui.label(format!(
            "Single session · {:.4} · Alert above {:.4}",
            score.single_day_score, fit.single_day_alert_above
        ));
        ui.label(format!(
            "Fitted on {} patterns from {} to {}",
            fit.training_patterns, fit.training_from, fit.training_through
        ));
        ui.label(format!(
            "Set the alert level on {} patterns from {} to {}",
            fit.calibration_patterns, fit.calibration_from, fit.calibration_through
        ));
    });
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

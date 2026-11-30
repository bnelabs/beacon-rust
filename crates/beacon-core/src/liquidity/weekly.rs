//! Matched historical comparison of market activity and dated Fed borrowing.

use chrono::{DateTime, Datelike, Days, NaiveDate, NaiveTime, Utc, Weekday};
use chrono_tz::America::New_York;
use serde::{Deserialize, Serialize};

use crate::primary_credit::Archive;
use crate::{Result, digest, invalid};

use super::{
    Feature, Market, Model, SessionValues, date, deviations, features, prepare_market, rounded,
};

pub const RECIPE: &str = "us-weekly-funding-1.0.0";
const TRAIN: usize = 52;
const CALIBRATE: usize = 26;
const HISTORY_WEEKS: u64 = 91;
const CREDIT_SCALE_FLOOR: f64 = 0.05;
const MIN_SESSIONS: usize = 3;
const CREDIT_INDEX: usize = 6;
const REPO_VOLUME_INDEX: usize = 4;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub funding: super::Input,
    pub borrowing: Archive,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub input_sha256: String,
    pub market_input_sha256: String,
    pub borrowing_input_sha256: String,
    pub input: Input,
    pub features: Vec<Feature>,
    pub weeks: Vec<ScoredWeek>,
    pub unavailable: Vec<Unavailable>,
    pub periods: Vec<Window>,
    pub episodes: Vec<Window>,
}

impl Report {
    pub fn run(mut input: Input) -> Result<Self> {
        input.funding.validate()?;
        if !input.funding.selection.markets.contains(&Market::Us) {
            return Err(invalid(
                "Choose a funding report that includes the United States.",
            ));
        }
        input.borrowing.validate()?;
        input.funding.selection.markets.sort_unstable();
        input.funding.batches.sort_by_key(|batch| batch.part);
        let training_features = weekly_features();
        let daily = prepare_market(Market::Us, &input.funding.batches).ready;
        let received = input
            .funding
            .batches
            .iter()
            .map(|batch| batch.retrieved_at)
            .max()
            .expect("a validated selection has provider batches");
        let (weeks, unavailable) = compare_weeks(
            &daily,
            &input.borrowing,
            input.funding.selection.from,
            input.funding.selection.through,
            received,
            &training_features,
        );
        let windows = ReviewWindows {
            weeks: &weeks,
            unavailable: &unavailable,
        };
        Ok(Self {
            recipe: RECIPE.into(),
            input_sha256: digest(&input)?,
            market_input_sha256: digest(&input.funding)?,
            borrowing_input_sha256: input.borrowing.input_sha256.clone(),
            periods: windows.periods(
                input.funding.selection.from,
                input.funding.selection.through,
            ),
            episodes: windows.episodes(),
            input,
            features: training_features,
            weeks,
            unavailable,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        if self.recipe != RECIPE || self.input_sha256 != digest(&self.input)? {
            return Err(invalid(
                "The weekly funding version or input checksum differs.",
            ));
        }
        let rebuilt = Self::run(self.input.clone())?;
        if &rebuilt != self {
            return Err(invalid("The weekly funding results did not reproduce."));
        }
        Ok(rebuilt)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    RepoRate,
    FedBorrowing,
    FundingMarkets,
    JointFunding,
}

const METHODS: [Method; 4] = [
    Method::RepoRate,
    Method::FedBorrowing,
    Method::FundingMarkets,
    Method::JointFunding,
];

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Score {
    pub method: Method,
    pub score: f64,
    pub alert_above: f64,
    pub alert: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ScoredWeek {
    pub wednesday: NaiveDate,
    pub checked_at: DateTime<Utc>,
    pub market_days: Vec<NaiveDate>,
    pub borrowing: Borrowing,
    pub values: Vec<f64>,
    pub training_from: NaiveDate,
    pub training_through: NaiveDate,
    pub calibration_from: NaiveDate,
    pub calibration_through: NaiveDate,
    pub scores: [Score; 4],
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Borrowing {
    pub release_date: NaiveDate,
    pub public_by: DateTime<Utc>,
    pub usd_millions: i64,
    pub prior_public_by: DateTime<Utc>,
    pub prior_usd_millions: i64,
    pub week_change_usd_millions: i64,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    WeeklyCutoffPending,
    MissingFedRelease,
    FedReleaseAfterCutoff,
    PriorFedWeekUnavailable,
    TooFewMarketSessions,
    TooFewEarlierWeeks,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Unavailable {
    pub wednesday: NaiveDate,
    pub checked_at: DateTime<Utc>,
    pub reason: Reason,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Window {
    pub label: String,
    pub source: Option<String>,
    pub from: NaiveDate,
    pub through: NaiveDate,
    pub eligible: usize,
    pub scored: usize,
    pub methods: [WindowScore; 4],
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WindowScore {
    pub method: Method,
    pub weeks_alerted: usize,
    pub first_alert: Option<DateTime<Utc>>,
}

fn weekly_features() -> Vec<Feature> {
    let mut result = features(Market::Us);
    result[REPO_VOLUME_INDEX].label =
        "Largest repo trading volume change from its recent median".into();
    result.push(Feature {
        label: "Change in Wednesday Fed primary credit".into(),
        unit: "log change in billions of US dollars plus one".into(),
        minimum_scale: CREDIT_SCALE_FLOOR,
    });
    result
}

fn weekly_cutoff(wednesday: NaiveDate) -> DateTime<Utc> {
    wednesday
        .checked_add_days(Days::new(3))
        .expect("the reviewed range ends within the date bounds")
        .and_time(NaiveTime::MIN)
        .and_local_timezone(New_York)
        .single()
        .expect("midnight in New York")
        .to_utc()
}

fn fed_week(
    archive: &Archive,
    day: NaiveDate,
    cutoff: DateTime<Utc>,
) -> std::result::Result<Borrowing, Reason> {
    let find = |day| {
        archive
            .releases
            .binary_search_by_key(&day, |release| release.observed_on)
            .ok()
            .map(|index| &archive.releases[index])
    };
    let current = find(day).ok_or(Reason::MissingFedRelease)?;
    let public_by = current.public_by();
    if public_by > cutoff {
        return Err(Reason::FedReleaseAfterCutoff);
    }
    let prior = find(day - Days::new(7))
        .filter(|release| release.public_by() <= cutoff)
        .ok_or(Reason::PriorFedWeekUnavailable)?;
    Ok(Borrowing {
        release_date: current.released_on,
        public_by,
        usd_millions: current.usd_millions,
        prior_public_by: prior.public_by(),
        prior_usd_millions: prior.usd_millions,
        week_change_usd_millions: current.usd_millions - prior.usd_millions,
    })
}

fn market_week(daily: &[SessionValues], day: NaiveDate) -> &[SessionValues] {
    let from = day - Days::new(6);
    let start = daily.partition_point(|entry| entry.day < from);
    let end = daily.partition_point(|entry| entry.day <= day);
    &daily[start..end]
}

fn inputs_for(days: &[SessionValues], credit: &Borrowing) -> Vec<f64> {
    let mut values = days[0].values.clone();
    for day in &days[1..] {
        for (index, (peak, &value)) in values.iter_mut().zip(&day.values).enumerate() {
            if (index == REPO_VOLUME_INDEX && value.abs() > peak.abs())
                || (index != REPO_VOLUME_INDEX && value > *peak)
            {
                *peak = value;
            }
        }
    }
    let log_balance = |millions| (millions as f64 / 1_000.0).ln_1p();
    values.push(rounded(
        log_balance(credit.usd_millions) - log_balance(credit.prior_usd_millions),
    ));
    values
}

fn compare_weeks(
    daily: &[SessionValues],
    archive: &Archive,
    from: NaiveDate,
    through: NaiveDate,
    received: DateTime<Utc>,
    features: &[Feature],
) -> (Vec<ScoredWeek>, Vec<Unavailable>) {
    let first_offset =
        (7 + Weekday::Wed.num_days_from_monday() - from.weekday().num_days_from_monday()) % 7;
    let first = from + Days::new(first_offset.into());
    let mut earlier: Vec<SessionValues> = Vec::new();
    let mut scored = Vec::new();
    let mut unavailable = Vec::new();
    for day in std::iter::successors(Some(first), |day| day.checked_add_days(Days::new(7)))
        .take_while(|day| *day <= through)
    {
        let cutoff = weekly_cutoff(day);
        let market = market_week(daily, day);
        let inputs = if cutoff > received {
            Err(Reason::WeeklyCutoffPending)
        } else if market.len() < MIN_SESSIONS {
            Err(Reason::TooFewMarketSessions)
        } else {
            fed_week(archive, day, cutoff)
        };
        match inputs {
            Ok(credit) => {
                let values = inputs_for(market, &credit);
                let history = earlier
                    .len()
                    .checked_sub(TRAIN + CALIBRATE)
                    .map(|start| &earlier[start..])
                    .filter(|history| history[0].day >= day - Days::new(HISTORY_WEEKS * 7));
                if let Some(history) = history {
                    scored.push(ScoredWeek {
                        wednesday: day,
                        checked_at: cutoff,
                        market_days: market.iter().map(|session| session.day).collect(),
                        borrowing: credit,
                        training_from: history[0].day,
                        training_through: history[TRAIN - 1].day,
                        calibration_from: history[TRAIN].day,
                        calibration_through: history[TRAIN + CALIBRATE - 1].day,
                        scores: scores(features, history, &values),
                        values: values.clone(),
                    });
                } else {
                    unavailable.push(Unavailable {
                        wednesday: day,
                        checked_at: cutoff,
                        reason: Reason::TooFewEarlierWeeks,
                    });
                }
                earlier.push(SessionValues { day, values });
            }
            Err(reason) => unavailable.push(Unavailable {
                wednesday: day,
                checked_at: cutoff,
                reason,
            }),
        }
    }
    (scored, unavailable)
}

fn scores(features: &[Feature], history: &[SessionValues], current: &[f64]) -> [Score; 4] {
    let (training, calibration) = history.split_at(TRAIN);
    let market = Model::from_training(&features[..CREDIT_INDEX], training);
    let joint = Model::from_training(features, training);
    let score = |values: &[f64]| {
        let all = deviations(&joint.scales, values);
        [
            rounded(all[0].abs()),
            rounded(all[CREDIT_INDEX].max(0.0)),
            market.score(&all[..CREDIT_INDEX]),
            joint.score(&all),
        ]
    };
    let calibrated: Vec<_> = calibration.iter().map(|week| score(&week.values)).collect();
    let result = score(current);
    std::array::from_fn(|index| {
        let mut earlier: Vec<_> = calibrated.iter().map(|scores| scores[index]).collect();
        earlier.sort_unstable_by(f64::total_cmp);
        let alert_above = earlier[CALIBRATE - 2];
        Score {
            method: METHODS[index],
            score: result[index],
            alert_above,
            alert: result[index] > alert_above,
        }
    })
}

struct ReviewWindows<'a> {
    weeks: &'a [ScoredWeek],
    unavailable: &'a [Unavailable],
}

impl ReviewWindows<'_> {
    fn summarize(
        &self,
        label: &str,
        source: Option<&str>,
        from: NaiveDate,
        through: NaiveDate,
        intersect: bool,
    ) -> Window {
        let inside = |day: NaiveDate| {
            day >= from && (if intersect { day - Days::new(6) } else { day }) <= through
        };
        let scored: Vec<_> = self
            .weeks
            .iter()
            .filter(|week| inside(week.wednesday))
            .collect();
        let missing = self
            .unavailable
            .iter()
            .filter(|week| inside(week.wednesday))
            .count();
        Window {
            label: label.into(),
            source: source.map(str::to_owned),
            from,
            through,
            eligible: scored.len() + missing,
            scored: scored.len(),
            methods: std::array::from_fn(|index| {
                let mut alerts = scored.iter().filter(|week| week.scores[index].alert);
                let first_alert = alerts.next().map(|week| week.checked_at);
                WindowScore {
                    method: METHODS[index],
                    weeks_alerted: usize::from(first_alert.is_some()) + alerts.count(),
                    first_alert,
                }
            }),
        }
    }

    fn periods(&self, from: NaiveDate, through: NaiveDate) -> Vec<Window> {
        [
            ("Earlier history", from, date(2025, 1, 7)),
            ("Later evaluation", date(2025, 1, 8), date(2026, 10, 28)),
            ("After the fixed evaluation", date(2026, 10, 29), through),
        ]
        .into_iter()
        .filter_map(|(label, start, end)| {
            let start = start.max(from);
            let end = end.min(through);
            (start <= end).then(|| self.summarize(label, None, start, end, false))
        })
        .collect()
    }

    fn episodes(&self) -> Vec<Window> {
        [
            ("September 2019 repo stress", "https://www.federalreserve.gov/econres/notes/feds-notes/what-happened-in-money-markets-in-september-2019-20200227.html", date(2019, 9, 16), date(2019, 9, 18)),
            ("March 2020 dash for cash", "https://www.federalreserve.gov/publications/2020-november-financial-stability-report-borrowing.htm", date(2020, 3, 16), date(2020, 3, 20)),
            ("March 2023 banking stress", "https://www.federalreserve.gov/publications/2023-may-financial-stability-report-funding-risks.htm", date(2023, 3, 10), date(2023, 3, 23)),
            ("April 2025 comparison", "https://www.financialresearch.gov/annual-reports/2025-annual-report/", date(2025, 4, 2), date(2025, 4, 16)),
            ("Late 2025 repo pressure", "https://www.newyorkfed.org/medialibrary/media/markets/omo/omo2025-pdf.pdf", date(2025, 9, 24), date(2025, 12, 31)),
        ]
        .into_iter()
        .map(|(label, source, from, through)| self.summarize(label, Some(source), from, through, true))
        .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_cutoff;

    #[test]
    fn a_late_release_or_missing_previous_wednesday_cannot_supply_a_value() {
        let bytes = include_bytes!("../../../../fixtures/primary-credit/fed-march-2023.json");
        let mut archive = Archive::read(bytes).unwrap();
        let day = date(2023, 3, 15);
        let early = parse_cutoff("2023-03-16T20:29:59Z").unwrap();
        assert_eq!(
            fed_week(&archive, day, early),
            Err(Reason::FedReleaseAfterCutoff)
        );
        let on_time = parse_cutoff("2023-03-16T20:30:00Z").unwrap();
        let visible = fed_week(&archive, day, on_time).unwrap();
        assert_eq!(visible.week_change_usd_millions, 148_272);
        assert_eq!(
            weekly_cutoff(day),
            parse_cutoff("2023-03-18T04:00:00Z").unwrap()
        );
        archive.releases.remove(0);
        assert_eq!(
            fed_week(&archive, day, on_time),
            Err(Reason::PriorFedWeekUnavailable)
        );
        assert_eq!(
            fed_week(
                &archive,
                date(2023, 3, 29),
                weekly_cutoff(date(2023, 3, 29))
            ),
            Err(Reason::MissingFedRelease)
        );
    }

    #[test]
    fn all_methods_share_calibration_and_an_extra_borrowing_move_changes_the_joint_score() {
        let features = weekly_features();
        let day = date(2024, 1, 3);
        let history: Vec<_> = (0..TRAIN + CALIBRATE)
            .map(|index| SessionValues {
                day: day + Days::new((index * 7) as u64),
                values: vec![index.rem_euclid(4) as f64, 5.0, 1.0, 0.0, 0.0, 5.0, 0.0],
            })
            .collect();
        let typical = [2.0, 5.0, 1.0, 0.0, 0.0, 5.0, 0.0];
        let mut jump = typical;
        jump[CREDIT_INDEX] = 2.5;
        let normal = scores(&features, &history, &typical);
        let shock = scores(&features, &history, &jump);
        assert_eq!(normal[0], shock[0]);
        assert_eq!(normal[2], shock[2]);
        assert_eq!(normal[3].alert_above, shock[3].alert_above);
        assert!(!normal[3].alert && shock[3].alert);
        assert!(!normal[1].alert && shock[1].alert);
    }
}

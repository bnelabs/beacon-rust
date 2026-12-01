use chrono::{DateTime, Days, Utc};
use serde::Serialize;

use super::{
    FIRST_PROSPECTIVE, Gates, HistoricalWeek, METHODS, Method, Metrics, PairedError, Prediction,
    ProspectiveReceipt, RECIPE, bank_balance, billions, comparison_gates, credit_on, episodes,
    is_surge, issue_with_ranges, metrics, paired, within_range,
};
use crate::{Result, invalid, primary_credit, sha256};

pub const MAX_RECEIPT_BYTES: usize = 16 * 1024;
pub const MAX_RECEIPTS: usize = 1_040;
const MIN_SCORED_WEEKS: usize = 26;
// The historical Mac/Linux comparison differed by less than 1.5e-13.
const REPLAY_TOLERANCE: f64 = 1.0e-10;

pub struct VerifiedIssuance<'a> {
    receipt: ProspectiveReceipt<'a>,
    receipt_sha256: String,
    radii: [f64; 5],
    previous_usd_millions: i64,
}

/// Check the saved estimates against the exact input archives. The bytes still
/// need independent evidence that they were registered before the target date.
pub fn verify_issuance<'a>(
    bytes: &'a [u8],
    credit: &primary_credit::Archive,
    banks: &bank_balance::Archive,
) -> Result<VerifiedIssuance<'a>> {
    if bytes.len() > MAX_RECEIPT_BYTES {
        return Err(invalid("Choose a forecast receipt of at most 16 KiB."));
    }
    let receipt: ProspectiveReceipt<'a> = serde_json::from_slice(bytes)?;
    if receipt.recipe != RECIPE
        || receipt.credit_archive_sha256 != credit.input_sha256
        || receipt.bank_archive_sha256 != banks.input_sha256
    {
        return Err(invalid(
            "The forecast recipe or the issued input archive checksums differ.",
        ));
    }
    let target = receipt.forecast.target_wednesday;
    let (mut reproduced, radii) = issue_with_ranges(credit, banks, target, receipt.issued_at)?;
    if !receipt
        .forecast
        .predictions
        .iter()
        .zip(&reproduced.forecast.predictions)
        .all(|(saved, replay)| same_prediction(saved, replay))
    {
        return Err(invalid(
            "The saved forecasts differ from the issued inputs.",
        ));
    }
    reproduced.forecast.predictions = receipt.forecast.predictions;
    if receipt != reproduced {
        return Err(invalid("The forecast receipt details did not reproduce."));
    }
    let previous_usd_millions = credit_on(credit, target - Days::new(7))
        .expect("successful replay checked the prior Wednesday")
        .usd_millions;
    Ok(VerifiedIssuance {
        receipt,
        receipt_sha256: sha256(bytes),
        radii,
        previous_usd_millions,
    })
}

fn same_number(saved: f64, replay: f64) -> bool {
    (saved - replay).abs() <= REPLAY_TOLERANCE
}

fn same_prediction(saved: &Prediction, replay: &Prediction) -> bool {
    saved.method == replay.method
        && saved.surge_flag == replay.surge_flag
        && saved.usd_billions >= 0.0
        && same_number(saved.usd_billions, replay.usd_billions)
        && same_number(saved.log_level_before_clamp, replay.log_level_before_clamp)
        && match (saved.range_usd_billions, replay.range_usd_billions) {
            (Some([saved_low, saved_high]), Some([replay_low, replay_high])) => {
                saved_low >= 0.0
                    && saved_low <= saved_high
                    && same_number(saved_low, replay_low)
                    && same_number(saved_high, replay_high)
            }
            _ => false,
        }
}

#[derive(Serialize)]
pub struct ProspectiveReview<'a> {
    pub recipe: &'static str,
    pub known_by: DateTime<Utc>,
    pub outcome_archive_sha256: &'a str,
    pub verified_receipts: usize,
    pub scored_weeks: usize,
    pub pending_weeks: usize,
    pub missing_receipts_through_last_target: usize,
    pub observed_surges: usize,
    pub surge_episodes: usize,
    pub minimum_weeks_met: bool,
    pub prospective_gate: bool,
    pub methods: Option<[Metrics; 5]>,
    pub paired_errors: Option<[PairedError; 4]>,
    pub gates: Option<Gates>,
    pub weeks: Vec<ProspectiveWeek<'a>>,
}

#[derive(Serialize)]
pub struct ProspectiveWeek<'a> {
    pub receipt_sha256: &'a str,
    pub receipt: &'a ProspectiveReceipt<'a>,
    pub status: OutcomeStatus,
    pub outcome: Option<Outcome<'a>>,
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeStatus {
    AwaitingOutcome,
    Scored,
}

#[derive(Serialize)]
pub struct Outcome<'a> {
    pub source: &'a primary_credit::Release,
    pub public_by: DateTime<Utc>,
    pub known_by: DateTime<Utc>,
    pub observed_usd_billions: f64,
    pub observed_surge: bool,
    pub grades: [MethodGrade; 5],
}

#[derive(Serialize)]
pub struct MethodGrade {
    pub method: Method,
    pub absolute_error_usd_billions: f64,
    pub inside_range: bool,
    pub flag_matched_surge: bool,
    pub false_alert: bool,
}

pub fn grade<'a>(
    issued: &'a [VerifiedIssuance<'a>],
    outcomes: &'a primary_credit::Archive,
    known_by: DateTime<Utc>,
) -> Result<ProspectiveReview<'a>> {
    if issued.is_empty() || issued.len() > MAX_RECEIPTS {
        return Err(invalid(
            "Choose between 1 and 1,040 verified forecast receipts.",
        ));
    }
    outcomes.validate()?;
    let mut ordered: Vec<_> = issued.iter().collect();
    ordered.sort_unstable_by_key(|item| item.receipt.forecast.target_wednesday);
    if ordered.windows(2).any(|pair| {
        pair[0].receipt.forecast.target_wednesday == pair[1].receipt.forecast.target_wednesday
    }) {
        return Err(invalid(
            "There is more than one forecast for the same Wednesday.",
        ));
    }
    let reference = ordered[0];
    if ordered.iter().any(|item| item.receipt.issued_at > known_by) {
        return Err(invalid(
            "The grading cutoff is before an included forecast was recorded.",
        ));
    }
    if ordered.iter().any(|item| {
        item.receipt.calibration_weeks != reference.receipt.calibration_weeks
            || !item
                .radii
                .iter()
                .zip(&reference.radii)
                .all(|(&left, &right)| same_number(left, right))
    }) {
        return Err(invalid("The forecasts use different range calibrations."));
    }
    let last_target = ordered
        .last()
        .expect("verified input exists")
        .receipt
        .forecast
        .target_wednesday;
    let expected_receipts = (last_target - FIRST_PROSPECTIVE).num_weeks() as usize + 1;
    let mut scored = Vec::new();
    let mut weeks = Vec::with_capacity(ordered.len());
    for issuance in ordered {
        let receipt = &issuance.receipt;
        let available = credit_on(outcomes, receipt.forecast.target_wednesday)
            .filter(|release| release.public_by().max(release.retrieved_at) <= known_by);
        let outcome = available.map(|release| {
            let observed = billions(release.usd_millions);
            let surge = is_surge(issuance.previous_usd_millions, release.usd_millions);
            scored.push(HistoricalWeek {
                forecast: receipt.forecast.clone(),
                observed_usd_billions: observed,
                observed_surge: surge,
                outcome_public_by: release.public_by(),
                outcome_source_sha256: &release.source_sha256,
            });
            Outcome {
                source: release,
                public_by: release.public_by(),
                known_by: release.public_by().max(release.retrieved_at),
                observed_usd_billions: observed,
                observed_surge: surge,
                grades: std::array::from_fn(|index| {
                    let estimate = receipt.forecast.predictions[index];
                    MethodGrade {
                        method: METHODS[index],
                        absolute_error_usd_billions: (estimate.usd_billions - observed).abs(),
                        inside_range: within_range(
                            observed,
                            estimate
                                .range_usd_billions
                                .expect("verified forecast range"),
                        ),
                        flag_matched_surge: estimate.surge_flag && surge,
                        false_alert: estimate.surge_flag && !surge,
                    }
                }),
            }
        });
        weeks.push(ProspectiveWeek {
            receipt,
            receipt_sha256: &issuance.receipt_sha256,
            status: if outcome.is_some() {
                OutcomeStatus::Scored
            } else {
                OutcomeStatus::AwaitingOutcome
            },
            outcome,
        });
    }
    let observed_surges = scored.iter().filter(|week| week.observed_surge).count();
    let surge_episodes = episodes(&scored);
    let minimum_weeks_met = scored.len() >= MIN_SCORED_WEEKS;
    let methods = (!scored.is_empty()).then(|| {
        std::array::from_fn(|index| {
            metrics(&scored, index, reference.radii[index], observed_surges)
        })
    });
    let paired_errors =
        minimum_weeks_met.then(|| std::array::from_fn(|index| paired(&scored, index)));
    let gates = methods.as_ref().map(|methods| {
        comparison_gates(
            scored.len(),
            observed_surges,
            surge_episodes,
            methods,
            paired_errors.as_ref(),
        )
    });
    Ok(ProspectiveReview {
        recipe: RECIPE,
        known_by,
        outcome_archive_sha256: &outcomes.input_sha256,
        verified_receipts: issued.len(),
        scored_weeks: scored.len(),
        pending_weeks: issued.len() - scored.len(),
        missing_receipts_through_last_target: expected_receipts - issued.len(),
        observed_surges,
        surge_episodes,
        minimum_weeks_met,
        prospective_gate: minimum_weeks_met && gates.as_ref().is_some_and(Gates::passed),
        methods,
        paired_errors,
        gates,
        weeks,
    })
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;

    use super::*;
    use crate::parse_cutoff;

    const SEALED: &[u8] =
        include_bytes!("../../../../../fixtures/discount-window/forecast-2026-12-02.json");
    const CREDIT: &[u8] =
        include_bytes!("../../../../../fixtures/discount-window/h41-through-2026-11-25.json");
    const BANKS: &[u8] =
        include_bytes!("../../../../../fixtures/discount-window/h8-through-2026-11-27.json");

    fn archives() -> (primary_credit::Archive, bank_balance::Archive) {
        (
            primary_credit::Archive::read(CREDIT).unwrap(),
            bank_balance::Archive::read(BANKS).unwrap(),
        )
    }

    #[test]
    fn the_published_forecast_replays_and_waits_for_the_correct_wednesday() {
        let (credit, banks) = archives();
        let issued = [verify_issuance(SEALED, &credit, &banks).unwrap()];
        let before_issuance = parse_cutoff("2026-12-01T07:00:00Z").unwrap();
        assert!(grade(&issued, &credit, before_issuance).is_err());
        let known_by = parse_cutoff("2026-12-01T10:00:00Z").unwrap();
        let review = grade(&issued, &credit, known_by).unwrap();
        assert_eq!(review.verified_receipts, 1);
        assert_eq!(review.scored_weeks, 0);
        assert_eq!(review.pending_weeks, 1);
        assert_eq!(review.missing_receipts_through_last_target, 0);
        assert_eq!(review.weeks[0].receipt_sha256, sha256(SEALED));
        assert!(matches!(
            review.weeks[0].status,
            OutcomeStatus::AwaitingOutcome
        ));
        assert!(review.weeks[0].outcome.is_none() && review.methods.is_none());
        assert!(!review.prospective_gate);

        let duplicate = [
            verify_issuance(SEALED, &credit, &banks).unwrap(),
            verify_issuance(SEALED, &credit, &banks).unwrap(),
        ];
        assert!(grade(&duplicate, &credit, known_by).is_err());
    }

    #[test]
    fn changed_estimates_archives_and_late_issuance_are_refused() {
        let (credit, banks) = archives();
        for (path, value) in [
            (
                "/forecast/predictions/4/usd_billions",
                serde_json::json!(9.5),
            ),
            (
                "/forecast/predictions/4/range_usd_billions",
                serde_json::json!([0, 100]),
            ),
            ("/forecast/training_weeks", serde_json::json!(155)),
            ("/bank_archive_sha256", serde_json::json!("0".repeat(64))),
            ("/issued_at", serde_json::json!("2026-12-02T05:00:00Z")),
        ] {
            let mut changed: serde_json::Value = serde_json::from_slice(SEALED).unwrap();
            *changed.pointer_mut(path).unwrap() = value;
            let input = serde_json::to_vec(&changed).unwrap();
            assert!(verify_issuance(&input, &credit, &banks).is_err(), "{path}");
        }
    }

    #[test]
    fn grading_requires_both_publication_and_receipt_and_keeps_small_samples_in_research() {
        let (credit, banks) = archives();
        let issued = [verify_issuance(SEALED, &credit, &banks).unwrap()];
        // Fictional outcome for exercising the clock and score rules only.
        let retrieved_at = parse_cutoff("2026-12-03T22:01:00Z").unwrap();
        let mut outcomes = primary_credit::Archive::new();
        outcomes
            .insert(primary_credit::Release {
                observed_on: FIRST_PROSPECTIVE,
                released_on: NaiveDate::from_ymd_opt(2026, 12, 3).unwrap(),
                published_at: Some(parse_cutoff("2026-12-03T21:30:00Z").unwrap()),
                retrieved_at,
                usd_millions: 12_500,
                source_sha256: "1".repeat(64),
                calendar_date: None,
                clock_note: None,
            })
            .unwrap();
        let just_before_receipt = parse_cutoff("2026-12-03T22:00:59Z").unwrap();
        assert_eq!(
            grade(&issued, &outcomes, just_before_receipt)
                .unwrap()
                .scored_weeks,
            0
        );
        let scored = grade(&issued, &outcomes, retrieved_at).unwrap();
        assert_eq!(scored.scored_weeks, 1);
        assert_eq!(scored.observed_surges, 1);
        assert_eq!(scored.surge_episodes, 1);
        assert!(!scored.minimum_weeks_met && !scored.prospective_gate);
        assert!(scored.paired_errors.is_none());
        let result = scored.weeks[0].outcome.as_ref().unwrap();
        assert_eq!(result.known_by, retrieved_at);
        assert_eq!(result.observed_usd_billions, 12.5);
        assert!((result.grades[0].absolute_error_usd_billions - 3.614).abs() < 1.0e-10);
        assert!(result.grades[0].inside_range && !result.grades[0].flag_matched_surge);

        let mut date_only = primary_credit::Archive::new();
        let mut release = outcomes.releases[0].clone();
        release.published_at = None;
        date_only.insert(release).unwrap();
        assert_eq!(
            grade(&issued, &date_only, retrieved_at)
                .unwrap()
                .scored_weeks,
            0
        );
        let next_day = parse_cutoff("2026-12-04T05:00:00Z").unwrap();
        assert_eq!(
            grade(&issued, &date_only, next_day).unwrap().scored_weeks,
            1
        );
    }
}

//! Compare positions on one reporting date and in one currency.
pub mod eba;
use crate::{Result, Unit, digest, invalid, valid_sha256};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const RECIPE: &str = "portfolio-overlap-1.0.0";
pub const MAX_INPUT_BYTES: u64 = 8 * 1024 * 1024;
pub const MAX_REPORT_BYTES: u64 = 32 * 1024 * 1024;
const VERSION: u32 = 1;
const MAX_INSTITUTIONS: usize = 200;
const MAX_INSTRUMENTS: usize = 2_000;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    Units,
    Thousands,
    Millions,
    Billions,
}

impl Scale {
    pub fn label(self) -> &'static str {
        match self {
            Self::Units => "units",
            Self::Thousands => "thousands",
            Self::Millions => "millions",
            Self::Billions => "billions",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Label {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub name: String,
    pub scope: String,
    pub url: Option<String>,
    pub published_on: Option<NaiveDate>,
    pub body_sha256: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub schema_version: u32,
    pub observed_on: NaiveDate,
    pub currency: Unit,
    pub scale: Scale,
    pub source: Source,
    pub institutions: Vec<Label>,
    pub instruments: Vec<Label>,
    /// Rows are institutions. Columns are instruments. Null means unreported, zero means no position.
    pub positions: Vec<Vec<Option<f64>>>,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MissingPolicy {
    #[default]
    FailClosed,
    ExcludeInstitutions,
    ExcludeInstruments,
    ExcludeBoth,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UnwindRequest {
    pub instrument: String,
    /// Minimum share of the institution's gross positions in the input, from 0 to 1.
    pub minimum_share: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub missing_policy: MissingPolicy,
    pub unwind: Option<UnwindRequest>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub input: Input,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Quality {
    pub missing_positions: usize,
    pub retained_institutions: usize,
    pub retained_instruments: usize,
    pub excluded_institutions: Vec<String>,
    pub excluded_instruments: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Pair {
    pub left: usize,
    pub right: usize,
    pub signed_cosine: f64,
    pub name_overlap: f64,
    pub same_side_overlap: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Instrument {
    pub column: usize,
    pub gross_exposure: f64,
    pub net_exposure: f64,
    pub long_exposure: f64,
    pub short_exposure: f64,
    pub holders: usize,
    pub concentration: f64,
    pub effective_holders: f64,
    pub weight: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct System {
    pub gross_exposure: f64,
    pub weighted_mean_concentration: f64,
    pub raw_crowding: f64,
    pub normalized_crowding: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Holder {
    pub institution: String,
    pub position: f64,
    pub share_of_portfolio: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Unwind {
    pub instrument: String,
    pub minimum_share: f64,
    pub holders: Vec<Holder>,
    pub gross_exposure: f64,
    pub long_exposure: f64,
    pub short_exposure: f64,
    pub share_of_instrument: f64,
    pub share_of_system: f64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub recipe: String,
    pub input_sha256: String,
    pub case: Case,
    pub quality: Quality,
    pub pairs: Vec<Pair>,
    pub instruments: Vec<Instrument>,
    pub system: System,
    pub unwind: Option<Unwind>,
}

impl Report {
    pub fn run(case: Case) -> Result<Self> {
        let input = &case.input;
        input.verify()?;
        let (rows, columns, quality) = prepare(input, case.settings.missing_policy)?;
        let holdings: Vec<Vec<f64>> = rows
            .iter()
            .map(|&row| {
                columns
                    .iter()
                    .map(|&col| input.positions[row][col].expect("validated positions"))
                    .collect()
            })
            .collect();
        let row_gross: Vec<f64> = holdings
            .iter()
            .map(|row| row.iter().map(|value| value.abs()).sum())
            .collect();
        let gross: f64 = row_gross.iter().sum();
        if !gross.is_finite() {
            return Err(invalid(
                "The total gross positions are too large. Choose a larger amount scale.",
            ));
        }
        let instruments: Vec<_> = columns
            .iter()
            .enumerate()
            .map(|(position, &column)| instrument(&holdings, position, column, gross))
            .collect();
        if instruments
            .iter()
            .any(|entry| !entry.gross_exposure.is_finite())
        {
            return Err(invalid(
                "An instrument total is too large. Choose a larger amount scale.",
            ));
        }
        let count = rows.len() as f64;
        let raw: f64 = instruments
            .iter()
            .map(|entry| entry.weight * (entry.effective_holders / count))
            .sum();
        let system = System {
            gross_exposure: gross,
            weighted_mean_concentration: instruments
                .iter()
                .map(|entry| entry.weight * entry.concentration)
                .sum(),
            raw_crowding: raw.clamp(0.0, 1.0),
            normalized_crowding: if count == 1.0 || gross == 0.0 {
                0.0
            } else {
                ((raw - 1.0 / count) / (1.0 - 1.0 / count)).clamp(0.0, 1.0)
            },
        };
        let unwind = case
            .settings
            .unwind
            .as_ref()
            .map(|request| {
                if !request.minimum_share.is_finite()
                    || !(0.0..=1.0).contains(&request.minimum_share)
                {
                    return Err(invalid(
                        "Portfolio share must be between 0 and 100 percent.",
                    ));
                }
                let position = columns
                    .iter()
                    .position(|&column| input.instruments[column].id == request.instrument)
                    .ok_or_else(|| {
                        invalid("The selected instrument is absent from the analyzed positions.")
                    })?;
                let mut holders: Vec<_> = holdings
                    .iter()
                    .zip(&row_gross)
                    .zip(&rows)
                    .filter_map(|((row, &gross), &index)| {
                        let signed = row[position];
                        let share = ratio(signed.abs(), gross);
                        (signed != 0.0 && share >= request.minimum_share).then(|| Holder {
                            institution: input.institutions[index].id.clone(),
                            position: signed,
                            share_of_portfolio: share,
                        })
                    })
                    .collect();
                holders.sort_unstable_by(|left, right| left.institution.cmp(&right.institution));
                let (long, short) = holders.iter().fold((0.0, 0.0), |(long, short), holder| {
                    (
                        long + holder.position.max(0.0),
                        short + (-holder.position).max(0.0),
                    )
                });
                Ok(Unwind {
                    instrument: request.instrument.clone(),
                    minimum_share: request.minimum_share,
                    holders,
                    gross_exposure: long + short,
                    long_exposure: long,
                    short_exposure: short,
                    share_of_instrument: ratio(long + short, instruments[position].gross_exposure)
                        .min(1.0),
                    share_of_system: ratio(long + short, gross).min(1.0),
                })
            })
            .transpose()?;
        let pairs = compare(&holdings, &rows);
        let input_sha256 = digest(&(RECIPE, &case))?;
        Ok(Self {
            recipe: RECIPE.into(),
            input_sha256,
            case,
            quality,
            pairs,
            instruments,
            system,
            unwind,
        })
    }

    pub fn replay(&self) -> Result<Self> {
        if self.recipe != RECIPE || self.input_sha256 != digest(&(RECIPE, &self.case))? {
            return Err(invalid(
                "The portfolio overlap version or input checksum differs.",
            ));
        }
        let verified = Self::run(self.case.clone())?;
        if &verified != self {
            return Err(invalid(
                "The saved portfolio overlap result did not reproduce.",
            ));
        }
        Ok(verified)
    }

    pub fn pairs_csv(&self) -> Result<String> {
        let mut writer = csv::Writer::from_writer(Vec::new());
        let make_error = |_| invalid("Could not write the portfolio comparison CSV.");
        writer
            .write_record([
                "left_id",
                "left_name",
                "right_id",
                "right_name",
                "signed_cosine",
                "name_overlap",
                "same_side_overlap",
                "observed_on",
                "input_sha256",
            ])
            .map_err(make_error)?;
        let input = &self.case.input;
        for pair in &self.pairs {
            let left = &input.institutions[pair.left];
            let right = &input.institutions[pair.right];
            writer
                .serialize((
                    &left.id,
                    safe_csv_text(&left.name),
                    &right.id,
                    safe_csv_text(&right.name),
                    pair.signed_cosine,
                    pair.name_overlap,
                    pair.same_side_overlap,
                    input.observed_on,
                    &self.input_sha256,
                ))
                .map_err(make_error)?;
        }
        let contents = writer
            .into_inner()
            .map_err(|_| invalid("Could not finish the portfolio CSV."))?;
        String::from_utf8(contents).map_err(|_| invalid("The portfolio CSV contains invalid text."))
    }
}

fn safe_csv_text(value: &str) -> String {
    if value.starts_with(['=', '+', '-', '@']) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}

impl Input {
    fn verify(&self) -> Result<()> {
        if self.schema_version != VERSION || !self.currency.is_currency() {
            return Err(invalid(
                "Choose portfolio file version 1 and one supported currency.",
            ));
        }
        if self.institutions.is_empty()
            || self.institutions.len() > MAX_INSTITUTIONS
            || self.instruments.is_empty()
            || self.instruments.len() > MAX_INSTRUMENTS
            || self.positions.len() != self.institutions.len()
            || self
                .positions
                .iter()
                .any(|row| row.len() != self.instruments.len())
        {
            return Err(invalid(
                "Provide a rectangular table with 1 to 200 institutions and 1 to 2,000 instruments.",
            ));
        }
        if !valid_text(&self.source.name, 160)
            || !valid_text(&self.source.scope, 600)
            || self
                .source
                .url
                .as_deref()
                .is_some_and(|url| !url.starts_with("https://") || !valid_text(url, 2048))
            || self
                .source
                .body_sha256
                .as_deref()
                .is_some_and(|hash| !valid_sha256(hash))
            || self
                .source
                .published_on
                .is_some_and(|day| day < self.observed_on)
        {
            return Err(invalid(
                "The portfolio source, checksum, or publication date is invalid.",
            ));
        }
        for labels in [&self.institutions, &self.instruments] {
            let mut ids = BTreeSet::new();
            for label in labels {
                if label.id.len() > 64
                    || !label
                        .id
                        .starts_with(|character: char| character.is_ascii_alphanumeric())
                    || !label
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_.".contains(&byte))
                    || !valid_text(&label.name, 160)
                    || !ids.insert(&label.id)
                {
                    return Err(invalid(
                        "Institution and instrument IDs must be unique and use letters, digits, or ._- characters.",
                    ));
                }
            }
        }
        if self
            .positions
            .iter()
            .flatten()
            .flatten()
            .any(|value| !value.is_finite())
        {
            return Err(invalid("Every reported position must be finite."));
        }
        Ok(())
    }
}

fn valid_text(value: &str, max: usize) -> bool {
    !value.is_empty()
        && value.len() <= max
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn prepare(input: &Input, policy: MissingPolicy) -> Result<(Vec<usize>, Vec<usize>, Quality)> {
    let mut rows_missing = vec![false; input.institutions.len()];
    let mut columns_missing = vec![false; input.instruments.len()];
    let mut missing_positions = 0;
    for (index, row) in input.positions.iter().enumerate() {
        for (column, value) in row.iter().enumerate() {
            if value.is_none() {
                missing_positions += 1;
                rows_missing[index] = true;
                columns_missing[column] = true;
            }
        }
    }
    if missing_positions > 0 && policy == MissingPolicy::FailClosed {
        return Err(invalid(format!(
            "The portfolio has {missing_positions} unreported positions. Provide the values or select an explicit exclusion rule."
        )));
    }
    let retain = |mask: &[bool], labels: &[Label], allow_exclusion| {
        let mut retained = Vec::new();
        let mut excluded = Vec::new();
        for (index, &missing) in mask.iter().enumerate() {
            if allow_exclusion && missing {
                excluded.push(labels[index].id.clone());
            } else {
                retained.push(index);
            }
        }
        (retained, excluded)
    };
    let (rows, excluded_institutions) = retain(
        &rows_missing,
        &input.institutions,
        matches!(
            policy,
            MissingPolicy::ExcludeInstitutions | MissingPolicy::ExcludeBoth
        ),
    );
    let (columns, excluded_instruments) = retain(
        &columns_missing,
        &input.instruments,
        matches!(
            policy,
            MissingPolicy::ExcludeInstruments | MissingPolicy::ExcludeBoth
        ),
    );
    if rows.is_empty() || columns.is_empty() {
        return Err(invalid("The exclusion rule leaves no usable portfolio."));
    }
    let quality = Quality {
        missing_positions,
        retained_institutions: rows.len(),
        retained_instruments: columns.len(),
        excluded_institutions,
        excluded_instruments,
    };
    Ok((rows, columns, quality))
}

fn ratio(numerator: f64, denominator: f64) -> f64 {
    if denominator > 0.0 {
        numerator / denominator
    } else {
        0.0
    }
}

fn instrument(holdings: &[Vec<f64>], index: usize, column: usize, total: f64) -> Instrument {
    let mut long = 0.0;
    let mut short = 0.0;
    let mut holders = 0;
    for row in holdings {
        let value = row[index];
        long += value.max(0.0);
        short += (-value).max(0.0);
        holders += usize::from(value != 0.0);
    }
    let gross = long + short;
    let concentration = if holders == 0 {
        0.0
    } else {
        let squares: f64 = holdings
            .iter()
            .map(|row| (row[index].abs() / gross).powi(2))
            .sum();
        squares.clamp(1.0 / holders as f64, 1.0)
    };
    Instrument {
        column,
        gross_exposure: gross,
        net_exposure: long - short,
        long_exposure: long,
        short_exposure: short,
        holders,
        concentration,
        effective_holders: ratio(1.0, concentration).min(holders as f64),
        weight: ratio(gross, total).min(1.0),
    }
}

fn compare(holdings: &[Vec<f64>], indices: &[usize]) -> Vec<Pair> {
    let directions: Vec<_> = holdings
        .iter()
        .map(|row| {
            let max = row.iter().map(|value| value.abs()).fold(0.0, f64::max);
            let squares: f64 = row.iter().map(|value| ratio(*value, max).powi(2)).sum();
            let norm = squares.sqrt();
            row.iter()
                .map(|value| ratio(ratio(*value, max), norm))
                .collect::<Vec<_>>()
        })
        .collect();
    let mut pairs = Vec::with_capacity(indices.len() * (indices.len() - 1) / 2);
    for (left, left_row) in holdings.iter().enumerate() {
        for (right, right_row) in holdings.iter().enumerate().skip(left + 1) {
            let mut either = 0;
            let mut common = 0;
            let mut same_side = 0;
            for (&a, &b) in left_row.iter().zip(right_row) {
                either += usize::from(a != 0.0 || b != 0.0);
                common += usize::from(a != 0.0 && b != 0.0);
                same_side += usize::from(
                    a != 0.0 && b != 0.0 && a.is_sign_positive() == b.is_sign_positive(),
                );
            }
            let cosine = directions[left]
                .iter()
                .zip(&directions[right])
                .map(|(&a, &b)| a * b)
                .sum::<f64>();
            pairs.push(Pair {
                left: indices[left],
                right: indices[right],
                signed_cosine: cosine.clamp(-1.0, 1.0),
                name_overlap: ratio(common as f64, either as f64),
                same_side_overlap: ratio(same_side as f64, either as f64),
            });
        }
    }
    pairs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn case(positions: Vec<Vec<Option<f64>>>) -> Case {
        let labels = |prefix, count| {
            (0..count)
                .map(|index| Label {
                    id: format!("{prefix}{index}"),
                    name: format!("{prefix}{index}"),
                })
                .collect()
        };
        Case {
            input: Input {
                schema_version: VERSION,
                observed_on: NaiveDate::from_ymd_opt(2025, 6, 30).unwrap(),
                currency: Unit::Eur,
                scale: Scale::Millions,
                source: Source {
                    name: "Hand check".into(),
                    scope: "Three comparable positions".into(),
                    url: None,
                    published_on: None,
                    body_sha256: None,
                },
                institutions: labels("Bank", positions.len()),
                instruments: labels("Asset", positions[0].len()),
                positions,
            },
            settings: Settings::default(),
        }
    }

    fn approx(left: f64, right: f64) {
        assert!((left - right).abs() < 1e-12, "{left} versus {right}");
    }

    #[test]
    fn hand_case_matches_pinned_overlap_and_concentration() {
        let mut input = case(vec![
            vec![Some(1.0), Some(0.0), Some(0.0)],
            vec![Some(1.0), Some(1.0), Some(0.0)],
            vec![Some(0.0), Some(0.0), Some(2.0)],
        ]);
        input.settings.unwind = Some(UnwindRequest {
            instrument: "Asset0".into(),
            minimum_share: 0.5,
        });
        let report = Report::run(input).unwrap();
        approx(report.pairs[0].signed_cosine, 1.0 / 2.0_f64.sqrt());
        assert_eq!(report.pairs[0].name_overlap, 0.5);
        assert_eq!(report.pairs[0].same_side_overlap, 0.5);
        assert_eq!(report.pairs[1].signed_cosine, 0.0);
        assert_eq!(report.instruments[0].concentration, 0.5);
        assert_eq!(report.system.gross_exposure, 5.0);
        approx(report.system.normalized_crowding, 0.2);
        let check = report.unwind.as_ref().unwrap();
        assert_eq!(check.holders.len(), 2);
        assert_eq!(check.gross_exposure, 2.0);
        assert_eq!(check.share_of_instrument, 1.0);
        assert_eq!(report.replay().unwrap(), report);
        let mut corrupted = report;
        corrupted.pairs[0].name_overlap = 0.9;
        assert!(corrupted.replay().is_err());
    }

    #[test]
    fn shorts_and_genuine_zero_are_distinct() {
        let mut input = case(vec![vec![Some(10.0)], vec![Some(-5.0)], vec![Some(0.0)]]);
        input.settings.unwind = Some(UnwindRequest {
            instrument: "Asset0".into(),
            minimum_share: 0.0,
        });
        let report = Report::run(input).unwrap();
        assert_eq!(report.pairs[0].signed_cosine, -1.0);
        assert_eq!(report.pairs[0].name_overlap, 1.0);
        assert_eq!(report.pairs[0].same_side_overlap, 0.0);
        assert_eq!(report.pairs[1].signed_cosine, 0.0);
        assert_eq!(report.unwind.as_ref().unwrap().holders.len(), 2);
        assert_eq!(report.instruments[0].short_exposure, 5.0);
        assert_eq!(report.instruments[0].net_exposure, 5.0);
    }

    #[test]
    fn checking_a_threshold_with_no_matching_positions_returns_positive_zero() {
        let mut input = case(vec![
            vec![Some(40.0), Some(60.0)],
            vec![Some(-20.0), Some(80.0)],
        ]);
        input.settings.unwind = Some(UnwindRequest {
            instrument: "Asset0".into(),
            minimum_share: 1.0,
        });
        let check = Report::run(input).unwrap().unwind.unwrap();
        assert!(check.holders.is_empty());
        for amount in [
            check.gross_exposure,
            check.long_exposure,
            check.short_exposure,
            check.share_of_instrument,
            check.share_of_system,
        ] {
            assert_eq!(amount.to_bits(), 0.0_f64.to_bits());
        }
    }

    #[test]
    fn exclusions_use_both_original_axes_and_keep_the_input() {
        let mut input = case(vec![
            vec![Some(4.0), None],
            vec![Some(0.0), Some(1.0)],
            vec![Some(4.0), Some(2.0)],
        ]);
        assert!(Report::run(input.clone()).is_err());
        input.settings.missing_policy = MissingPolicy::ExcludeBoth;
        let report = Report::run(input.clone()).unwrap();
        assert_eq!(report.case, input);
        assert_eq!(report.quality.excluded_institutions, ["Bank0"]);
        assert_eq!(report.quality.excluded_instruments, ["Asset1"]);
        assert_eq!((report.pairs[0].left, report.pairs[0].right), (1, 2));
        assert_eq!(report.system.gross_exposure, 4.0);
        assert_eq!(report.system.normalized_crowding, 0.0);
    }

    #[test]
    fn zero_books_and_invalid_inputs_have_explicit_outcomes() {
        let mut input = case(vec![vec![Some(0.0)]; 2]);
        let report = Report::run(input.clone()).unwrap();
        assert_eq!(report.system.gross_exposure, 0.0);
        assert_eq!(report.system.normalized_crowding, 0.0);
        assert_eq!(report.instruments[0].effective_holders, 0.0);
        input.input.currency = Unit::Percent;
        assert!(Report::run(input.clone()).is_err());
        input.input.currency = Unit::Usd;
        input.input.positions[0][0] = Some(f64::INFINITY);
        assert!(Report::run(input).is_err());
    }
}

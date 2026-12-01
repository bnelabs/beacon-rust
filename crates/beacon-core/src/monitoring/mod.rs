mod checks;
mod payload;
mod schedule;

use std::collections::{BTreeMap, VecDeque};
use std::str::FromStr;

use chrono::{DateTime, Days, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use crate::model::{Cadence, Observation, Series, Unit};
use crate::{Result, digest, invalid, valid_sha256};

use checks::MAX_PROVIDER_CHECKS;
pub use checks::{CheckReceipt, ProviderCheck};
pub use payload::ProviderBatch;
pub use payload::pinned::{PublicRequest, public_request};
pub use schedule::{RefreshTicket, ScheduleView};
use schedule::{Schedule, ScheduledCheck};

const POLICY: &str = "beacon-monitoring-v1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Feed {
    FredRrp,
    EcbEstr,
    BisCreditRatio,
    BisCreditGap,
    NyFedSofr,
    NyFedSofr99,
    NyFedEffr,
    NyFedObfr,
    BoeBankRate,
    BoeSonia,
    BlsCpi,
    FdicChaseDeposits,
    WorldBankUsBankCredit,
    CftcTreasuryNetShort,
    ImfUsHouseholdDebt,
    NyFedOvernightRrp,
    EcbBankLcr,
    EcbBankCet1,
    EcbBankNpl,
    OfrDvpOvernight,
    OfrDvpOver30,
    OfrDvpOvernightFinal,
    OfrDvpOver30Final,
}

#[derive(Debug, Serialize)]
pub struct Contract {
    pub id: &'static str,
    pub title: &'static str,
    pub provider: &'static str,
    pub series_key: &'static str,
    pub unit: Unit,
    pub cadence: Cadence,
    pub citation: &'static str,
    pub source_url: &'static str,
    pub terms_url: &'static str,
    pub fresh_days: u64,
    pub initial_days: u64,
    pub overlap_days: u64,
}

impl Contract {
    fn series(&self) -> Series {
        Series {
            provider: self.provider.into(),
            series_key: self.series_key.into(),
            unit: self.unit,
            cadence: self.cadence,
            source: self.source_url.into(),
            terms: self.terms_url.into(),
        }
    }
}

const CONTRACTS: [Contract; Feed::ALL.len()] = [
    Contract {
        id: "fred-rrp",
        title: "Overnight reverse repos",
        provider: "FRED",
        series_key: "RRPONTSYD",
        unit: Unit::UsdBillions,
        cadence: Cadence::Daily,
        citation: "Federal Reserve Bank of New York via FRED",
        source_url: "https://fred.stlouisfed.org/series/RRPONTSYD",
        terms_url: "https://fred.stlouisfed.org/legal/terms/",
        fresh_days: 7,
        initial_days: 45,
        overlap_days: 14,
    },
    Contract {
        id: "ecb-estr",
        title: "Euro short-term rate",
        provider: "ECB",
        series_key: "EST.B.EU000A2X2A25.WT",
        unit: Unit::Percent,
        cadence: Cadence::Daily,
        citation: "European Central Bank",
        source_url: "https://data.ecb.europa.eu/data/datasets/EST/EST.B.EU000A2X2A25.WT",
        terms_url: "https://www.ecb.europa.eu/services/disclaimer/html/index.en.html",
        fresh_days: 7,
        initial_days: 45,
        overlap_days: 14,
    },
    Contract {
        id: "bis-credit-ratio",
        title: "US credit-to-GDP ratio",
        provider: "BIS",
        series_key: "BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.A",
        unit: Unit::PercentOfGdp,
        cadence: Cadence::Quarterly,
        citation: "Bank for International Settlements",
        source_url: "https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.A",
        terms_url: "https://data.bis.org/help/legal",
        fresh_days: 240,
        initial_days: 730,
        overlap_days: 365,
    },
    Contract {
        id: "bis-credit-gap",
        title: "US credit-to-GDP gap",
        provider: "BIS",
        series_key: "BIS:WS_CREDIT_GAP(1.0)/Q.US.P.A.C",
        unit: Unit::PercentagePoints,
        cadence: Cadence::Quarterly,
        citation: "Bank for International Settlements",
        source_url: "https://data.bis.org/topics/CREDIT_GAPS/BIS%2CWS_CREDIT_GAP%2C1.0/Q.US.P.A.C",
        terms_url: "https://data.bis.org/help/legal",
        fresh_days: 240,
        initial_days: 730,
        overlap_days: 365,
    },
    nyfed(
        "nyfed-sofr",
        "US secured overnight rate",
        "SOFR/percentRate",
        "https://www.newyorkfed.org/markets/reference-rates/sofr",
    ),
    nyfed(
        "nyfed-sofr-99",
        "US secured rate at the 99th percentile",
        "SOFR/percentPercentile99",
        "https://www.newyorkfed.org/markets/reference-rates/sofr",
    ),
    nyfed(
        "nyfed-effr",
        "Effective federal funds rate",
        "EFFR/percentRate",
        "https://www.newyorkfed.org/markets/reference-rates/effr",
    ),
    nyfed(
        "nyfed-obfr",
        "US overnight bank funding rate",
        "OBFR/percentRate",
        "https://www.newyorkfed.org/markets/reference-rates/obfr",
    ),
    boe(
        "boe-bank-rate",
        "UK policy rate (Bank Rate)",
        "IUDBEDR",
        "https://www.bankofengland.co.uk/boeapps/database/Bank-Rate.asp",
        "Bank of England · Open Government Licence v3.0",
    ),
    boe(
        "boe-sonia",
        "UK overnight funding rate (SONIA)",
        "IUDSOIA",
        "https://www.bankofengland.co.uk/statistics/details/further-details-about-wholesale-interbank-sterling-market-data",
        "SONIA and/or SONIA Compounded Index data licensed under the Open Government Licence v3.0 and copyright the Governor and Company of the Bank of England. The trade marks “Bank of England” and “SONIA” are registered trade marks of the Bank of England.",
    ),
    Contract {
        id: "bls-cpi",
        title: "US consumer price index (CPI)",
        provider: "BLS",
        series_key: "CUUR0000SA0",
        unit: Unit::Index1982To1984,
        cadence: Cadence::Monthly,
        citation: "U.S. Bureau of Labor Statistics",
        source_url: "https://www.bls.gov/cpi/factsheets/cpi-series-ids.htm",
        terms_url: "https://www.bls.gov/developers/termsOfService.htm",
        fresh_days: 65,
        initial_days: 730,
        overlap_days: 90,
    },
    Contract {
        id: "fdic-chase-deposits",
        title: "JPMorgan Chase Bank domestic deposits",
        provider: "FDIC",
        series_key: "CERT:628/DEPDOM",
        unit: Unit::UsdBillions,
        cadence: Cadence::Quarterly,
        citation: "Federal Deposit Insurance Corporation · BankFind Suite",
        source_url: "https://banks.data.fdic.gov/bankfind-suite/bankfind/details/628",
        terms_url: "https://api.fdic.gov/banks/docs/",
        fresh_days: 190,
        initial_days: 1100,
        overlap_days: 365,
    },
    Contract {
        id: "world-bank-us-bank-credit",
        title: "US bank credit to the private sector",
        provider: "World Bank",
        series_key: "WDI:2/USA/FD.AST.PRVT.GD.ZS",
        unit: Unit::PercentOfGdp,
        cadence: Cadence::Annual,
        citation: "World Bank · World Development Indicators · CC BY 4.0",
        source_url: "https://data.worldbank.org/indicator/FD.AST.PRVT.GD.ZS?locations=US",
        terms_url: "https://creativecommons.org/licenses/by/4.0/",
        fresh_days: 730,
        initial_days: 3660,
        overlap_days: 730,
    },
    Contract {
        id: "cftc-treasury-net-short",
        title: "10-year Treasury futures net short",
        provider: "CFTC",
        series_key: "TFF:FUTURES_ONLY/043602/LEVERAGED_MONEY/SHORT_MINUS_LONG",
        unit: Unit::Contracts,
        cadence: Cadence::Irregular,
        citation: "Commodity Futures Trading Commission · Leveraged funds · Short minus long",
        source_url: "https://publicreportinghub.cftc.gov/Commitments-of-Traders/TFF-Futures-Only/gpe5-46if",
        terms_url: "https://www.cftc.gov/WebPolicy/index.htm",
        fresh_days: 14,
        initial_days: 120,
        overlap_days: 28,
    },
    Contract {
        id: "imf-us-household-debt",
        title: "US household debt",
        provider: "IMF",
        series_key: "GDD:HH_ALL/USA",
        unit: Unit::PercentOfGdp,
        cadence: Cadence::Annual,
        citation: "International Monetary Fund · Global Debt Database · Historical household debt",
        source_url: "https://www.imf.org/external/datamapper/HH_ALL@GDD/USA",
        terms_url: "https://www.imf.org/en/About/copyright-and-terms",
        fresh_days: 900,
        initial_days: 3660,
        overlap_days: 730,
    },
    Contract {
        id: "nyfed-overnight-rrp",
        title: "Overnight reverse repos",
        provider: "NYFed",
        series_key: "RP:REVERSE_REPO/OVERNIGHT/TREASURY/AMT_ACCEPTED_SUM",
        unit: Unit::UsdBillions,
        cadence: Cadence::Daily,
        citation: "Federal Reserve Bank of New York · Reverse Repo Operations",
        source_url: "https://www.newyorkfed.org/markets/desk-operations/reverse-repo",
        terms_url: "https://www.newyorkfed.org/privacy/termsofuse",
        fresh_days: 7,
        initial_days: 45,
        overlap_days: 14,
    },
    ecb_supervision(
        "ecb-bank-lcr",
        "ECB bank liquidity coverage",
        "SUP.Q.B01.W0._Z.I3017._T.SII._Z._Z._Z.PCT.C",
        "https://data.ecb.europa.eu/data/datasets/SUP/SUP.Q.B01.W0._Z.I3017._T.SII._Z._Z._Z.PCT.C",
    ),
    ecb_supervision(
        "ecb-bank-cet1",
        "ECB bank core capital",
        "SUP.Q.B01.W0._Z.I4008._T.SII._Z._Z._Z.PCT.C",
        "https://data.ecb.europa.eu/data/datasets/SUP/SUP.Q.B01.W0._Z.I4008._T.SII._Z._Z._Z.PCT.C",
    ),
    ecb_supervision(
        "ecb-bank-npl",
        "ECB bank problem loans",
        "SUP.Q.B01.W0._Z.I7005._T.SII._Z._Z._Z.PCT.C",
        "https://data.ecb.europa.eu/data/datasets/SUP/SUP.Q.B01.W0._Z.I7005._T.SII._Z._Z._Z.PCT.C",
    ),
    ofr_repo(
        "ofr-repo-overnight-open",
        "US overnight and open repo (preliminary)",
        "REPO-DVP_OV_OO-P",
        7,
    ),
    ofr_repo(
        "ofr-repo-over-30d",
        "US repo over 30 days (preliminary)",
        "REPO-DVP_OV_G30-P",
        7,
    ),
    ofr_repo(
        "ofr-repo-overnight-open-final",
        "US overnight and open repo (final)",
        "REPO-DVP_OV_OO-F",
        185,
    ),
    ofr_repo(
        "ofr-repo-over-30d-final",
        "US repo over 30 days (final)",
        "REPO-DVP_OV_G30-F",
        185,
    ),
];

const fn ofr_repo(
    id: &'static str,
    title: &'static str,
    series_key: &'static str,
    fresh_days: u64,
) -> Contract {
    Contract {
        id,
        title,
        provider: "OFR",
        series_key,
        unit: Unit::UsdBillions,
        cadence: Cadence::Daily,
        citation: "Office of Financial Research · Short-term Funding Monitor",
        source_url: "https://www.financialresearch.gov/short-term-funding-monitor/datasets/repo/",
        terms_url: "https://www.financialresearch.gov/legal-notices/",
        fresh_days,
        initial_days: 4_383,
        overlap_days: 92,
    }
}

const fn ecb_supervision(
    id: &'static str,
    title: &'static str,
    series_key: &'static str,
    source_url: &'static str,
) -> Contract {
    Contract {
        id,
        title,
        provider: "ECB",
        series_key,
        unit: Unit::Percent,
        cadence: Cadence::Quarterly,
        citation: "ECB statistics · Supervisory Banking Statistics",
        source_url,
        terms_url: "https://www.ecb.europa.eu/stats/ecb_statistics/governance_and_quality_framework/html/usage_policy.en.html",
        fresh_days: 180,
        initial_days: 4_383,
        overlap_days: 1_095,
    }
}

const fn boe(
    id: &'static str,
    title: &'static str,
    series_key: &'static str,
    source_url: &'static str,
    citation: &'static str,
) -> Contract {
    Contract {
        id,
        title,
        provider: "Bank of England",
        series_key,
        unit: Unit::Percent,
        cadence: Cadence::Daily,
        citation,
        source_url,
        terms_url: "https://www.bankofengland.co.uk/legal",
        fresh_days: 7,
        initial_days: 45,
        overlap_days: 14,
    }
}

const fn nyfed(
    id: &'static str,
    title: &'static str,
    series_key: &'static str,
    source_url: &'static str,
) -> Contract {
    Contract {
        id,
        title,
        provider: "NYFed",
        series_key,
        unit: Unit::Percent,
        cadence: Cadence::Daily,
        citation: "Federal Reserve Bank of New York",
        source_url,
        terms_url: "https://www.newyorkfed.org/markets/reference-rates-terms-of-use",
        fresh_days: 7,
        initial_days: 45,
        overlap_days: 14,
    }
}

impl Feed {
    pub const ALL: [Self; 23] = [
        Self::FredRrp,
        Self::EcbEstr,
        Self::BisCreditRatio,
        Self::BisCreditGap,
        Self::NyFedSofr,
        Self::NyFedSofr99,
        Self::NyFedEffr,
        Self::NyFedObfr,
        Self::BoeBankRate,
        Self::BoeSonia,
        Self::BlsCpi,
        Self::FdicChaseDeposits,
        Self::WorldBankUsBankCredit,
        Self::CftcTreasuryNetShort,
        Self::ImfUsHouseholdDebt,
        Self::NyFedOvernightRrp,
        Self::EcbBankLcr,
        Self::EcbBankCet1,
        Self::EcbBankNpl,
        Self::OfrDvpOvernight,
        Self::OfrDvpOver30,
        Self::OfrDvpOvernightFinal,
        Self::OfrDvpOver30Final,
    ];

    pub const fn supports_refresh(self) -> bool {
        !matches!(self, Self::FredRrp)
    }

    pub fn contract(self) -> &'static Contract {
        &CONTRACTS[self as usize]
    }

    pub fn display_title(self) -> &'static str {
        match self {
            Self::FredRrp => "FRED reverse repos (saved history)",
            _ => self.contract().title,
        }
    }

    pub fn measure_description(self) -> Option<&'static str> {
        Some(match self {
            Self::EcbBankLcr => {
                "Liquid assets relative to 30 days of stressed cash outflows (LCR). Aggregate for banks directly supervised by the ECB. The reporting group can change."
            }
            Self::EcbBankCet1 => {
                "Core capital as a share of risk-weighted assets (CET1). Aggregate for banks directly supervised by the ECB. The reporting group can change."
            }
            Self::EcbBankNpl => {
                "Problem loans as a share of eligible loans (NPL). The denominator excludes central-bank cash and other demand deposits. Aggregate for banks directly supervised by the ECB."
            }
            Self::OfrDvpOvernight | Self::OfrDvpOver30 => {
                "Amount outstanding in the US centrally cleared delivery-versus-payment repo market. Preliminary figures usually follow one trading day later. Withheld values appear as unavailable."
            }
            Self::OfrDvpOvernightFinal | Self::OfrDvpOver30Final => {
                "Amount outstanding in the US centrally cleared delivery-versus-payment repo market. OFR publishes these final figures after its quarterly review."
            }
            _ => return None,
        })
    }
}

impl FromStr for Feed {
    type Err = crate::Error;

    fn from_str(name: &str) -> Result<Self> {
        Self::ALL
            .into_iter()
            .find(|feed| feed.contract().id == name)
            .ok_or_else(|| invalid(format!("Unknown monitoring feed {name:?}.")))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    pub from: NaiveDate,
    pub through: NaiveDate,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResponseEvidence {
    pub response_sha256: String,
    pub metadata_sha256: Option<String>,
    pub request_window: Window,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hosted_retrieved_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifiedObservation {
    pub observation: Observation,
    pub first_seen_at: DateTime<Utc>,
    pub certified_at: DateTime<Utc>,
    pub response: ResponseEvidence,
}

impl VerifiedObservation {
    fn visible_at(&self, cutoff: DateTime<Utc>) -> bool {
        self.certified_at <= cutoff && self.observation.known_at(self.first_seen_at, cutoff)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    Available,
    CredentialsRequired,
    Unavailable,
    Rejected,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Refresh {
    pub started_at: DateTime<Utc>,
    pub finished_at: DateTime<Utc>,
    pub health: Health,
    pub detail: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Freshness {
    Unavailable,
    Fresh,
    Stale,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    AtOrAbove,
    AtOrBelow,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Threshold {
    pub direction: Direction,
    pub amount: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Alert {
    pub raised_at: DateTime<Utc>,
    pub period: NaiveDate,
    pub revision: u32,
    pub value: f64,
    pub rule: Threshold,
    pub response_sha256: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MonitorHistory {
    feed: Feed,
    observations: Vec<VerifiedObservation>,
    // Older archives held only the most recent check here.
    refresh: Option<Refresh>,
    threshold: Option<Threshold>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    schedule: Option<Schedule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    last_scheduled: Option<ScheduledCheck>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    alerts: Vec<Alert>,
    #[serde(default, skip_serializing_if = "is_false")]
    threshold_active: bool,
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    provider_checks: VecDeque<ProviderCheck>,
}

#[derive(Debug, Serialize)]
pub struct View {
    pub contract: &'static Contract,
    pub display_title: &'static str,
    pub cutoff: DateTime<Utc>,
    pub freshness: Freshness,
    pub latest_available_period: Option<NaiveDate>,
    pub latest_refresh: Option<Refresh>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub provider_checks: Vec<ProviderCheck>,
    pub policy_version: &'static str,
    pub input_digest: Option<String>,
    pub observations: Vec<VerifiedObservation>,
    pub threshold: Option<Threshold>,
    pub threshold_met: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub schedule: Option<ScheduleView>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<Alert>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl Threshold {
    fn is_met(self, value: f64) -> bool {
        match self.direction {
            Direction::AtOrAbove => value >= self.amount,
            Direction::AtOrBelow => value <= self.amount,
        }
    }
}

impl MonitorHistory {
    pub fn new(feed: Feed) -> Self {
        Self {
            feed,
            observations: Vec::new(),
            refresh: None,
            threshold: None,
            schedule: None,
            last_scheduled: None,
            alerts: Vec::new(),
            threshold_active: false,
            provider_checks: VecDeque::new(),
        }
    }

    pub fn feed(&self) -> Feed {
        self.feed
    }

    pub(crate) fn validate_stored(&self) -> Result<()> {
        self.validate_schedule()?;
        self.validate_checks()?;
        if self
            .threshold
            .is_some_and(|threshold| !threshold.amount.is_finite())
            || self
                .refresh
                .as_ref()
                .is_some_and(|refresh| refresh.finished_at < refresh.started_at)
        {
            return Err(invalid(
                "Invalid stored threshold or monitoring refresh timestamps.",
            ));
        }
        let series = self.feed.contract().series();
        let mut revisions = BTreeMap::new();
        for row in &self.observations {
            let data = &row.observation;
            data.validate_series(&series)?;
            let evidence = &row.response;
            let window = evidence.request_window;
            if row.certified_at < row.first_seen_at
                || evidence
                    .hosted_retrieved_at
                    .is_some_and(|at| at > row.first_seen_at)
                || !(window.from..=window.through).contains(&data.period)
                || !valid_sha256(&evidence.response_sha256)
                || evidence
                    .metadata_sha256
                    .as_deref()
                    .is_some_and(|hash| !valid_sha256(hash))
                || revisions
                    .insert((data.period, data.revision), row)
                    .is_some()
            {
                return Err(invalid(
                    "Invalid stored observation revision or response evidence.",
                ));
            }
        }
        if (self.threshold_active && self.threshold.is_none())
            || self
                .alerts
                .windows(2)
                .any(|pair| pair[0].raised_at > pair[1].raised_at)
            || self.alerts.iter().any(|alert| {
                !alert.rule.amount.is_finite()
                    || !alert.rule.is_met(alert.value)
                    || !revisions
                        .get(&(alert.period, alert.revision))
                        .is_some_and(|row| {
                            row.observation.value == Some(alert.value)
                                && row.visible_at(alert.raised_at)
                                && row.response.response_sha256 == alert.response_sha256
                                && self.is_fresh(alert.period, alert.raised_at)
                        })
            })
        {
            return Err(invalid(
                "An alert disagrees with its certified observation or threshold.",
            ));
        }
        Ok(())
    }

    pub fn window(&self, today: NaiveDate) -> Window {
        let contract = self.feed.contract();
        let latest = self
            .observations
            .iter()
            .map(|row| row.observation.period)
            .max()
            .filter(|day| *day <= today);
        let days = latest
            .map_or(contract.initial_days, |day| {
                (today - day).num_days() as u64 + contract.overlap_days
            })
            .min(contract.initial_days);
        Window {
            from: today
                .checked_sub_days(Days::new(days))
                .unwrap_or(NaiveDate::MIN),
            through: today,
        }
    }

    pub fn set_threshold(&mut self, threshold: Option<Threshold>) -> Result<()> {
        if threshold.is_some_and(|rule| !rule.amount.is_finite()) {
            return Err(invalid(
                "The threshold must be a finite number in the series unit.",
            ));
        }
        if self.threshold != threshold {
            self.threshold = threshold;
            self.threshold_active = false;
        }
        Ok(())
    }

    /// Record the first fresh breach of the current rule. Keep an episode open across missing data.
    pub fn evaluate_threshold(&mut self, at: DateTime<Utc>) {
        let Some(rule) = self.threshold else { return };
        if self.alerts.last().is_some_and(|alert| alert.raised_at > at) {
            return;
        }
        let latest = self
            .observations
            .iter()
            .filter(|row| row.visible_at(at))
            .max_by_key(|row| (row.observation.period, row.observation.revision));
        let Some(row) = latest.filter(|row| self.is_fresh(row.observation.period, at)) else {
            return;
        };
        let Some(value) = row.observation.value else {
            return;
        };
        let reached = rule.is_met(value);
        if reached && !self.threshold_active {
            self.alerts.push(Alert {
                raised_at: at,
                period: row.observation.period,
                revision: row.observation.revision,
                value,
                rule,
                response_sha256: row.response.response_sha256.clone(),
            });
        }
        self.threshold_active = reached;
    }

    /// Persist one independently certified refresh. An older attempt cannot overwrite a newer one.
    pub fn accept(
        &mut self,
        batch: ProviderBatch,
        started_at: DateTime<Utc>,
        received_at: DateTime<Utc>,
        certified_at: DateTime<Utc>,
    ) -> Result<Option<usize>> {
        if self.obsolete(started_at, certified_at) {
            return Ok(None);
        }
        if batch.feed != self.feed
            || !(started_at <= received_at && received_at <= certified_at)
            || batch
                .evidence
                .hosted_retrieved_at
                .is_some_and(|at| at > received_at)
        {
            return Err(invalid(
                "Refresh identity or timestamps do not match the feed.",
            ));
        }
        let latest = self.latest_by_period(None);
        let represented_periods = batch.rows.len();
        let blank_periods = batch.rows.iter().filter(|row| row.value.is_none()).count();
        let mut incoming = Vec::new();
        for mut row in batch.rows {
            if let Some(previous) = latest.get(&row.period) {
                let data = &previous.observation;
                if data.value == row.value && data.published_at == row.published_at {
                    continue;
                }
                row.revision = data
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| invalid("Observation revision limit reached."))?;
            }
            incoming.push(VerifiedObservation {
                observation: row,
                first_seen_at: received_at,
                certified_at,
                response: batch.evidence.clone(),
            });
        }
        let inserted = incoming.len();
        self.observations.extend(incoming);
        self.save_check(ProviderCheck {
            refresh: Refresh {
                started_at,
                finished_at: certified_at,
                health: Health::Available,
                detail: format!("{inserted} new or revised observations."),
            },
            request_window: Some(batch.evidence.request_window),
            receipt: Some(CheckReceipt {
                received_at,
                response_sha256: batch.evidence.response_sha256,
                metadata_sha256: batch.evidence.metadata_sha256,
                hosted_retrieved_at: batch.evidence.hosted_retrieved_at,
                represented_periods,
                blank_periods,
                inserted,
            }),
        });
        self.evaluate_threshold(certified_at);
        Ok(Some(inserted))
    }

    pub fn record_failure(
        &mut self,
        failure: Refresh,
        request_window: Option<Window>,
    ) -> Result<bool> {
        let check = ProviderCheck {
            refresh: failure,
            request_window,
            receipt: None,
        };
        if check.refresh.health == Health::Available || !check.is_consistent() {
            return Err(invalid("Invalid provider failure."));
        }
        if self.obsolete(check.refresh.started_at, check.refresh.finished_at) {
            return Ok(false);
        }
        self.save_check(check);
        Ok(true)
    }

    pub fn as_of(&self, cutoff: DateTime<Utc>) -> Result<View> {
        let contract = self.feed.contract();
        let observations: Vec<_> = self
            .latest_by_period(Some(cutoff))
            .into_values()
            .cloned()
            .collect();
        let last = observations
            .iter()
            .rfind(|row| row.observation.value.is_some());
        let latest_available_period = last.map(|row| row.observation.period);
        let freshness = match latest_available_period {
            Some(period) if self.is_fresh(period, cutoff) => Freshness::Fresh,
            Some(_) => Freshness::Stale,
            None => Freshness::Unavailable,
        };
        let threshold_met = match (self.threshold, freshness, observations.last()) {
            (Some(rule), Freshness::Fresh, Some(row)) => {
                row.observation.value.map(|value| rule.is_met(value))
            }
            _ => None,
        };
        let input_digest = (!observations.is_empty())
            .then(|| digest(&(POLICY, contract, cutoff, &observations)))
            .transpose()?;
        let provider_checks: Vec<_> = self
            .provider_checks
            .iter()
            .take_while(|check| check.refresh.finished_at <= cutoff)
            .cloned()
            .collect();
        let latest_refresh = provider_checks
            .last()
            .map(|check| &check.refresh)
            .or_else(|| {
                self.refresh
                    .as_ref()
                    .filter(|refresh| refresh.finished_at <= cutoff)
            })
            .cloned();
        Ok(View {
            contract,
            display_title: self.feed.display_title(),
            cutoff,
            freshness,
            latest_available_period,
            latest_refresh,
            provider_checks,
            policy_version: POLICY,
            input_digest,
            observations,
            threshold: self.threshold,
            threshold_met,
            schedule: self.schedule_view(),
            alerts: self
                .alerts
                .iter()
                .filter(|alert| alert.raised_at <= cutoff)
                .cloned()
                .collect(),
        })
    }

    fn is_fresh(&self, period: NaiveDate, cutoff: DateTime<Utc>) -> bool {
        (0..=self.feed.contract().fresh_days as i64)
            .contains(&(cutoff.date_naive() - period).num_days())
    }

    fn obsolete(&self, started_at: DateTime<Utc>, finished_at: DateTime<Utc>) -> bool {
        self.provider_checks
            .back()
            .map(|check| &check.refresh)
            .or(self.refresh.as_ref())
            .is_some_and(|refresh| {
                refresh.started_at >= started_at || refresh.finished_at > finished_at
            })
    }

    fn save_check(&mut self, check: ProviderCheck) {
        if let Some(refresh) = self.refresh.take() {
            self.provider_checks.push_back(ProviderCheck {
                refresh,
                request_window: None,
                receipt: None,
            });
        }
        if self.provider_checks.len() >= MAX_PROVIDER_CHECKS {
            self.provider_checks.pop_front();
        }
        self.provider_checks.push_back(check);
    }

    fn validate_checks(&self) -> Result<()> {
        if (self.refresh.is_some() && !self.provider_checks.is_empty())
            || self.provider_checks.len() > MAX_PROVIDER_CHECKS
            || self
                .provider_checks
                .iter()
                .any(|check| !check.is_consistent())
            || self
                .provider_checks
                .iter()
                .zip(self.provider_checks.iter().skip(1))
                .any(|(older, newer)| {
                    older.refresh.started_at >= newer.refresh.started_at
                        || older.refresh.finished_at > newer.refresh.finished_at
                })
        {
            return Err(invalid(
                "The saved provider checks have inconsistent evidence or timing.",
            ));
        }
        Ok(())
    }

    fn latest_by_period(
        &self,
        cutoff: Option<DateTime<Utc>>,
    ) -> BTreeMap<NaiveDate, &VerifiedObservation> {
        let mut latest: BTreeMap<_, &VerifiedObservation> = BTreeMap::new();
        for row in &self.observations {
            let observation = &row.observation;
            if cutoff.is_none_or(|at| row.visible_at(at)) {
                latest
                    .entry(observation.period)
                    .and_modify(|prev| {
                        if observation.revision > prev.observation.revision {
                            *prev = row;
                        }
                    })
                    .or_insert(row);
            }
        }
        latest
    }
}

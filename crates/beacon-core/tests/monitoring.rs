use beacon_core::monitoring::{
    Direction, Feed, Freshness, Health, MonitorHistory, ProviderBatch, Refresh, Threshold, Window,
};
use beacon_core::{Unit, parse_cutoff};
use chrono::{DateTime, Utc};

const FRED_METADATA: &str = include_str!("../../../fixtures/monitoring/fred-metadata.json");
const FRED: &str = include_str!("../../../fixtures/monitoring/fred-observations.json");
const ECB: &str = include_str!("../../../fixtures/monitoring/ecb-estr.csv");
const BIS_RATIO: &str = include_str!("../../../fixtures/monitoring/bis-credit-ratio.csv");
const BIS_GAP: &str = include_str!("../../../fixtures/monitoring/bis-credit-gap.csv");
const NYFED_SOFR: &str = r#"{"refRates":[
  {"effectiveDate":"2025-01-07","type":"SOFR","percentRate":3.12,"percentPercentile99":3.21},
  {"effectiveDate":"2025-01-08","type":"SOFR","percentRate":3.13,"percentPercentile99":3.24}
]}"#;
const BOE: &str = "DATE,IUDSOIA\r\n07 Jan 2025,3.1254\r\n08 Jan 2025,3.1302\r\n";
const CPI: &str = r#"{"status":"REQUEST_SUCCEEDED","Results":{"series":[{
  "seriesID":"CUUR0000SA0","data":[
    {"year":"2025","period":"M03","value":"319.1","footnotes":[{}]},
    {"year":"2025","period":"M02","value":"-","footnotes":[{"code":"X","text":"Synthetic missing month"}]},
    {"year":"2025","period":"M01","value":"316.1","footnotes":[{}]}
  ]
}]}}"#;

fn date(value: &str) -> DateTime<Utc> {
    parse_cutoff(value).unwrap()
}

fn window() -> Window {
    Window {
        from: date("2024-07-01").date_naive(),
        through: date("2025-01-12").date_naive(),
    }
}

fn batch(feed: Feed, raw: &str) -> ProviderBatch {
    let metadata = (feed == Feed::FredRrp).then_some(FRED_METADATA.as_bytes());
    ProviderBatch::parse(feed, window(), raw.as_bytes(), metadata).unwrap()
}

fn record(history: &mut MonitorHistory, batch: ProviderBatch, day: &str) -> Option<usize> {
    let time = date(day);
    history.accept(batch, time, time, time).unwrap()
}

#[test]
fn all_four_provider_contracts_preserve_identity_units_and_unknown_publication() {
    for (feed, raw, unit, latest) in [
        (Feed::FredRrp, FRED, Unit::UsdBillions, None),
        (Feed::EcbEstr, ECB, Unit::Percent, Some(3.1)),
        (
            Feed::BisCreditRatio,
            BIS_RATIO,
            Unit::PercentOfGdp,
            Some(127.25),
        ),
        (
            Feed::BisCreditGap,
            BIS_GAP,
            Unit::PercentagePoints,
            Some(-5.25),
        ),
    ] {
        let mut history = MonitorHistory::new(feed);
        assert_eq!(
            record(&mut history, batch(feed, raw), "2025-01-12"),
            Some(2)
        );
        let view = history.as_of(date("2025-01-12")).unwrap();
        let record = view.observations.last().unwrap();
        assert_eq!(record.observation.unit, unit);
        assert_eq!(record.observation.series_key, feed.contract().series_key);
        assert_eq!(record.observation.value, latest);
        assert_eq!(record.observation.published_at, None);
        assert_eq!(record.response.response_sha256.len(), 64);
    }
}

#[test]
fn new_york_fed_keeps_the_central_rate_and_upper_percentile_separate() {
    for (feed, body, expected) in [
        (Feed::NyFedSofr, NYFED_SOFR.to_owned(), 3.13),
        (Feed::NyFedSofr99, NYFED_SOFR.to_owned(), 3.24),
        (Feed::NyFedEffr, NYFED_SOFR.replace("SOFR", "EFFR"), 3.13),
        (Feed::NyFedObfr, NYFED_SOFR.replace("SOFR", "OBFR"), 3.13),
    ] {
        let mut history = MonitorHistory::new(feed);
        assert_eq!(
            record(&mut history, batch(feed, &body), "2025-01-10"),
            Some(2)
        );
        assert!(
            history
                .as_of(date("2025-01-09"))
                .unwrap()
                .observations
                .is_empty()
        );
        let current = history.as_of(date("2025-01-10")).unwrap();
        let observation = &current.observations.last().unwrap().observation;
        assert_eq!(observation.series_key, feed.contract().series_key);
        assert_eq!(observation.unit, Unit::Percent);
        assert_eq!(observation.value, Some(expected));
        assert_eq!(observation.published_at, None);
    }
    let missing = NYFED_SOFR.replace("percentPercentile99", "unused");
    assert!(ProviderBatch::parse(Feed::NyFedSofr99, window(), missing.as_bytes(), None).is_err());
    assert!(ProviderBatch::parse(Feed::NyFedEffr, window(), NYFED_SOFR.as_bytes(), None).is_err());
}

#[test]
fn bank_of_england_keeps_policy_and_overnight_rates_separate() {
    let bank_rate = BOE.replace("IUDSOIA", "IUDBEDR").replace("3.1302", "3.15");
    for (feed, raw, expected) in [
        (Feed::BoeBankRate, bank_rate.as_str(), 3.15),
        (Feed::BoeSonia, BOE, 3.1302),
    ] {
        let mut history = MonitorHistory::new(feed);
        assert_eq!(
            record(&mut history, batch(feed, raw), "2025-01-13"),
            Some(2)
        );
        let view = history.as_of(date("2025-01-14")).unwrap();
        let observed = &view.observations.last().unwrap().observation;
        assert_eq!(observed.series_key, feed.contract().series_key);
        assert_eq!(observed.unit, Unit::Percent);
        assert_eq!(observed.value, Some(expected));
        assert_eq!(observed.published_at, None);
    }
    assert!(ProviderBatch::parse(Feed::BoeBankRate, window(), BOE.as_bytes(), None).is_err());
    let extra = BOE.replace("DATE,IUDSOIA", "DATE,IUDSOIA,unit");
    assert!(ProviderBatch::parse(Feed::BoeSonia, window(), extra.as_bytes(), None).is_err());
}

#[test]
fn consumer_prices_keep_month_ends_missing_values_units_and_receipts() {
    let feed = Feed::BlsCpi;
    let window = Window {
        from: date("2025-01-15").date_naive(),
        through: date("2025-03-25").date_naive(),
    };
    let parse = |body: &str| ProviderBatch::parse(feed, window, body.as_bytes(), None);
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, parse(CPI).unwrap(), "2025-03-25"),
        Some(2)
    );
    assert!(
        history
            .as_of(date("2025-03-24"))
            .unwrap()
            .observations
            .is_empty()
    );
    let view = history.as_of(date("2025-03-25")).unwrap();
    let rows: Vec<_> = view
        .observations
        .iter()
        .map(|record| &record.observation)
        .collect();
    assert_eq!(rows[0].period, date("2025-01-31").date_naive());
    assert_eq!(rows[0].unit, Unit::Index1982To1984);
    assert_eq!(rows[0].value, Some(316.1));
    assert_eq!(rows[1].period, date("2025-02-28").date_naive());
    assert_eq!(rows[1].value, None);
    assert_eq!(rows[0].published_at, None);
    for changed in [
        CPI.replace("CUUR0000SA0", "CUSR0000SA0"),
        CPI.replace("M02", "M13"),
        CPI.replace("M02", "M01"),
        CPI.replace("2025", "2026"),
        CPI.replace("316.1", "0"),
    ] {
        assert!(parse(&changed).is_err());
    }
}

#[test]
fn rejected_metadata_cannot_mix_bis_ratio_and_gap_or_transform_units() {
    let metadata_drift = FRED_METADATA.replace("Billions of US Dollars", "Percent");
    assert!(
        ProviderBatch::parse(
            Feed::FredRrp,
            window(),
            FRED.as_bytes(),
            Some(metadata_drift.as_bytes())
        )
        .is_err()
    );
    assert!(ProviderBatch::parse(Feed::FredRrp, window(), FRED.as_bytes(), None).is_err());
    assert!(
        ProviderBatch::parse(Feed::BisCreditRatio, window(), BIS_GAP.as_bytes(), None).is_err()
    );
    assert!(
        ProviderBatch::parse(
            Feed::EcbEstr,
            window(),
            ECB.replace(",PC,0", ",PC,3").as_bytes(),
            None
        )
        .is_err()
    );
    let duplicate = format!("{BIS_RATIO}{}", BIS_RATIO.lines().last().unwrap());
    assert!(
        ProviderBatch::parse(Feed::BisCreditRatio, window(), duplicate.as_bytes(), None).is_err()
    );
    assert!(
        ProviderBatch::parse(
            Feed::EcbEstr,
            window(),
            ECB.replace(",A,F,", ",A,C,").as_bytes(),
            None
        )
        .is_err()
    );
}

#[test]
fn revision_first_seen_partial_failure_and_restart_keep_certified_history() {
    let mut ecb = MonitorHistory::new(Feed::EcbEstr);
    let mut bis = MonitorHistory::new(Feed::BisCreditRatio);
    let changed = ECB.replace("3.1,A", "3.05,A");
    assert_eq!(
        record(&mut ecb, batch(Feed::EcbEstr, ECB), "2025-01-08"),
        Some(2)
    );
    assert_eq!(
        record(
            &mut bis,
            batch(Feed::BisCreditRatio, BIS_RATIO),
            "2025-01-08"
        ),
        Some(2)
    );
    assert_eq!(
        record(&mut ecb, batch(Feed::EcbEstr, &changed), "2025-01-10"),
        Some(1)
    );
    assert_eq!(
        record(&mut ecb, batch(Feed::EcbEstr, &changed), "2025-01-12"),
        Some(0)
    );
    assert_eq!(
        record(&mut ecb, batch(Feed::EcbEstr, ECB), "2025-01-09"),
        None
    );
    let failed_at = date("2025-01-13");
    assert!(
        ecb.record_failure(Refresh {
            started_at: failed_at,
            finished_at: failed_at,
            health: Health::Rejected,
            detail: "Synthetic metadata drift.".into(),
        })
        .unwrap()
    );
    let bytes = serde_json::to_vec(&ecb).unwrap();
    let ecb: MonitorHistory = serde_json::from_slice(&bytes).unwrap();

    let early = ecb.as_of(date("2025-01-09")).unwrap();
    assert_eq!(early.observations[1].observation.value, Some(3.1));
    assert_eq!(early.observations[1].observation.revision, 1);
    let late = ecb.as_of(date("2025-01-20")).unwrap();
    assert_eq!(late.observations[1].observation.value, Some(3.05));
    assert_eq!(late.observations[1].observation.revision, 2);
    assert_eq!(late.observations[1].first_seen_at, date("2025-01-10"));
    assert_eq!(late.latest_refresh.unwrap().health, Health::Rejected);
    assert_eq!(late.freshness, Freshness::Stale);
    assert_eq!(
        bis.as_of(date("2025-01-20")).unwrap().freshness,
        Freshness::Fresh
    );
    assert!(early.input_digest.is_some() && late.input_digest.is_some());
    assert_ne!(early.input_digest, late.input_digest);
}

#[test]
fn threshold_checks_typed_values_only_while_the_latest_input_is_fresh() {
    let mut history = MonitorHistory::new(Feed::EcbEstr);
    history
        .set_threshold(Some(Threshold {
            direction: Direction::AtOrAbove,
            amount: 3.1,
        }))
        .unwrap();
    record(&mut history, batch(Feed::EcbEstr, ECB), "2025-01-08");
    assert_eq!(
        history.as_of(date("2025-01-09")).unwrap().threshold_met,
        Some(true)
    );
    assert_eq!(
        history.as_of(date("2025-01-17")).unwrap().threshold_met,
        None
    );
    assert!(
        history
            .set_threshold(Some(Threshold {
                direction: Direction::AtOrBelow,
                amount: f64::NAN
            }))
            .is_err()
    );
}

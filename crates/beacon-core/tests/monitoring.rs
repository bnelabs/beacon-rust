use beacon_core::monitoring::{
    Direction, Feed, Freshness, Health, MonitorHistory, ProviderBatch, Refresh, Threshold, Window,
    public_request,
};
use beacon_core::{Unit, parse_cutoff};
use chrono::{DateTime, Utc};

const FRED_METADATA: &str = include_str!("../../../fixtures/monitoring/fred-metadata.json");
const FRED: &str = include_str!("../../../fixtures/monitoring/fred-observations.json");
const DIRECT_RRP: &str = include_str!("../../../fixtures/monitoring/nyfed-overnight-rrp.json");
const ECB: &str = include_str!("../../../fixtures/monitoring/ecb-estr.csv");
const ECB_SUPERVISION: &str = include_str!("../../../fixtures/monitoring/ecb-supervision.csv");
const BIS_RATIO: &str = include_str!("../../../fixtures/monitoring/bis-credit-ratio.csv");
const BIS_GAP: &str = include_str!("../../../fixtures/monitoring/bis-credit-gap.csv");
const FDIC_DEPOSITS: &str = include_str!("../../../fixtures/monitoring/fdic-deposits.json");
const WORLD_BANK_CREDIT: &str = include_str!("../../../fixtures/monitoring/world-bank-credit.json");
const OFR_REPO: &str = include_str!("../../../fixtures/monitoring/ofr-repo.json");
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
fn ofr_repo_preserves_disclosure_gaps_and_receipts() {
    let feed = Feed::OfrDvpOvernight;
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, batch(feed, OFR_REPO), "2025-01-13"),
        Some(4)
    );
    assert_eq!(
        record(&mut history, batch(feed, OFR_REPO), "2025-01-14"),
        Some(0)
    );
    assert!(
        history
            .as_of(date("2025-01-12"))
            .unwrap()
            .observations
            .is_empty()
    );
    let original = history.as_of(date("2025-01-14")).unwrap();
    assert_eq!(original.contract.unit, Unit::UsdBillions);
    assert_eq!(original.contract.series_key, "REPO-DVP_OV_OO-P");
    assert_eq!(
        original
            .observations
            .iter()
            .map(|row| row.observation.value)
            .collect::<Vec<_>>(),
        [Some(1250.00000000025), Some(0.0), None, None]
    );
    assert!(original.observations.iter().all(|row| {
        row.observation.published_at.is_none() && row.first_seen_at == date("2025-01-13")
    }));

    let revised = OFR_REPO.replace(r#"["2025-01-10", null]"#, r#"["2025-01-10", 180000000000]"#);
    assert_eq!(
        record(&mut history, batch(feed, &revised), "2025-01-15"),
        Some(1)
    );
    assert_eq!(
        history.as_of(date("2025-01-14")).unwrap().input_digest,
        original.input_digest
    );
    let later = history.as_of(date("2025-01-15")).unwrap();
    assert_eq!(later.observations[3].observation.value, Some(180.0));
    assert_eq!(later.observations[3].observation.revision, 2);

    let final_source = OFR_REPO
        .replace("REPO-DVP_OV_OO-P", "REPO-DVP_OV_OO-F")
        .replace("Preliminary", "Final");
    let mut final_history = MonitorHistory::new(Feed::OfrDvpOvernightFinal);
    assert_eq!(
        record(
            &mut final_history,
            batch(Feed::OfrDvpOvernightFinal, &final_source),
            "2025-02-01"
        ),
        Some(4)
    );
    assert!(
        final_history
            .as_of(date("2025-01-31"))
            .unwrap()
            .observations
            .is_empty()
    );
    assert_eq!(
        final_history.as_of(date("2025-02-01")).unwrap().freshness,
        Freshness::Fresh
    );
}

#[test]
fn ofr_repo_checks_the_exact_market_term_release_and_units() {
    let feed = Feed::OfrDvpOvernight;
    for changed in [
        OFR_REPO.replace("OV_OO-P", "OV_G30-P"),
        OFR_REPO.replace("OV_OO-P", "OV_OO-F"),
        OFR_REPO.replace("Preliminary", "Final"),
        OFR_REPO.replace("Outstanding Volume", "Transaction Volume"),
        OFR_REPO.replace(r#""name": "USD""#, r#""name": "EUR""#),
        OFR_REPO.replace(r#""magnitude": 0"#, r#""magnitude": 3"#),
        OFR_REPO.replace("1250000000000.25", "-1"),
        OFR_REPO.replace("Daily", "Monthly"),
        OFR_REPO.replace("2025-01-08", "2025-01-07"),
        OFR_REPO.replace("2025-01-08", "2025-01-14"),
        OFR_REPO.replace(r#"["2025-01-09", null]"#, r#"["2025-01-09", 42]"#),
    ] {
        assert!(ProviderBatch::parse(feed, window(), changed.as_bytes(), None).is_err());
    }
    for feed in [
        feed,
        Feed::OfrDvpOver30,
        Feed::OfrDvpOvernightFinal,
        Feed::OfrDvpOver30Final,
    ] {
        let request = public_request(feed, window()).unwrap();
        assert_eq!(request.parameters["mnemonic"], feed.contract().series_key);
        assert_eq!(request.parameters["start_date"], "2024-07-01");
        assert_eq!(request.parameters["end_date"], "2025-01-12");
        assert_eq!(request.parameters["remove_nulls"], "false");
    }
}

#[test]
fn ecb_supervision_keeps_the_quarter_end_availability_and_revisions() {
    let feed = Feed::EcbBankLcr;
    let window = Window {
        from: date("2025-01-15").date_naive(),
        through: date("2025-09-10").date_naive(),
    };
    let parse = |csv: &str| ProviderBatch::parse(feed, window, csv.as_bytes(), None).unwrap();
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, parse(ECB_SUPERVISION), "2025-09-11"),
        Some(2)
    );
    assert_eq!(
        record(&mut history, parse(ECB_SUPERVISION), "2025-09-12"),
        Some(0)
    );
    assert!(
        history
            .as_of(date("2025-09-10"))
            .unwrap()
            .observations
            .is_empty()
    );
    let original = history.as_of(date("2025-09-12")).unwrap();
    assert_eq!(original.observations[0].observation.value, Some(143.25));
    assert_eq!(original.observations[0].observation.published_at, None);
    assert_eq!(
        original.observations[0].observation.period,
        date("2025-03-31").date_naive()
    );
    assert_eq!(
        original.observations[1].observation.period,
        date("2025-06-30").date_naive()
    );
    assert_eq!(original.observations[1].observation.value, None);
    let repaired = ECB_SUPERVISION.replace("2025-Q2,,M", "2025-Q2,0,A");
    assert_eq!(
        record(&mut history, parse(&repaired), "2025-09-13"),
        Some(1)
    );
    let later = history.as_of(date("2025-09-13")).unwrap();
    assert_eq!(later.observations[1].observation.value, Some(0.0));
    assert_eq!(later.observations[1].observation.revision, 2);
    assert_eq!(
        history.as_of(date("2025-09-12")).unwrap().input_digest,
        original.input_digest
    );
    assert_eq!(
        history.as_of(date("2026-01-01")).unwrap().freshness,
        Freshness::Stale
    );
}

#[test]
fn ecb_supervision_refuses_mixed_groups_and_unusable_provider_rows() {
    let feed = Feed::EcbBankLcr;
    let window = Window {
        from: date("2025-01-01").date_naive(),
        through: date("2025-07-01").date_naive(),
    };
    for changed in [
        ECB_SUPERVISION.replace(",B01,", ",FR,"),
        ECB_SUPERVISION.replace(",SII,", ",LSI,"),
        ECB_SUPERVISION.replace("_T.SII.", "GSI.SII."),
        ECB_SUPERVISION.replace(",PC,0", ",PC,1"),
        ECB_SUPERVISION.replace(",P3M,", ",P1M,"),
        ECB_SUPERVISION.replace(",M,F,", ",M,C,"),
        ECB_SUPERVISION.replace(",A,F,", ",A,C,"),
        ECB_SUPERVISION.replace(",A,F,", ",M,F,"),
        ECB_SUPERVISION.replace("2025-Q2", "2025-Q1"),
        ECB_SUPERVISION.replace("2025-Q2", "2025-Q3"),
        ECB_SUPERVISION.replace("2025-Q2", "2025-Q0"),
    ] {
        assert!(ProviderBatch::parse(feed, window, changed.as_bytes(), None).is_err());
    }
    assert!(
        ProviderBatch::parse(Feed::EcbBankNpl, window, ECB_SUPERVISION.as_bytes(), None).is_err()
    );
    for feed in [Feed::EcbBankLcr, Feed::EcbBankCet1, Feed::EcbBankNpl] {
        let request = public_request(feed, window).unwrap();
        assert!(
            request
                .url
                .ends_with(feed.contract().series_key.strip_prefix("SUP.").unwrap())
        );
        assert_eq!(request.parameters["startPeriod"], "2025-Q1");
        assert_eq!(request.parameters["endPeriod"], "2025-Q3");
    }
}

#[test]
fn saved_fred_history_keeps_its_earlier_cutoff_checksum() {
    let saved: MonitorHistory = serde_json::from_value(serde_json::json!({
        "feed": "fred_rrp",
        "observations": [{
            "observation": { "provider": "FRED", "series_key": "RRPONTSYD", "period": "2025-01-08",
                "revision": 1, "published_at": null, "unit": "usd_billions", "value": 1.8 },
            "first_seen_at": "2025-01-09T00:00:01Z", "certified_at": "2025-01-09T00:00:02Z",
            "response": { "response_sha256": "1".repeat(64), "metadata_sha256": "2".repeat(64),
                "request_window": { "from": "2025-01-01", "through": "2025-01-15" } },
        }],
    }))
    .unwrap();
    let view = saved.as_of(date("2025-01-09")).unwrap();
    assert_eq!(view.display_title, "FRED reverse repos (saved history)");
    assert_eq!(
        view.input_digest.as_deref(),
        Some("fc0898a90403b7fb4dde83227476a69f0bd8d6320822b58e1b1f1ad0a64874b9")
    );
}

#[test]
fn overnight_reverse_repos_sum_only_accepted_treasury_cash() {
    let feed = Feed::NyFedOvernightRrp;
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, batch(feed, DIRECT_RRP), "2025-01-11"),
        Some(2)
    );
    assert_eq!(
        record(&mut history, batch(feed, DIRECT_RRP), "2025-01-12"),
        Some(0)
    );
    let before_revision = history.as_of(date("2025-01-12")).unwrap();
    let rows = &before_revision.observations;
    assert_eq!(rows[0].observation.value, Some(1.2));
    assert_eq!(rows[1].observation.value, Some(0.0));
    assert_eq!(rows[1].observation.period, date("2025-01-10").date_naive());
    assert_eq!(rows[1].observation.published_at, None);
    assert_eq!(rows[1].first_seen_at, date("2025-01-11"));
    assert_ne!(
        rows[0].observation.series_key,
        Feed::FredRrp.contract().series_key
    );
    let modified = DIRECT_RRP.replace("200000000", "400000000");
    assert_eq!(
        record(&mut history, batch(feed, &modified), "2025-01-13"),
        Some(1)
    );
    let revised = history.as_of(date("2025-01-13")).unwrap();
    assert_eq!(revised.observations[0].observation.value, Some(1.4));
    assert_eq!(revised.observations[0].observation.revision, 2);
    assert_eq!(
        history.as_of(date("2025-01-12")).unwrap().observations,
        *rows
    );
}

#[test]
fn overnight_reverse_repos_reject_incomplete_operation_results() {
    let feed = Feed::NyFedOvernightRrp;
    let corruptions = [
        DIRECT_RRP.replace("Example D", "Example C"),
        DIRECT_RRP.replace("1300000000", "1400000000"),
        DIRECT_RRP.replace("2025-01-08", "2025-02-01"),
        DIRECT_RRP.replace("\"term\":\"Overnight\"", "\"term\":null"),
        DIRECT_RRP.replace(
            "\"auctionStatus\":\"Results\"",
            "\"auctionStatus\":\"Announcement\"",
        ),
        DIRECT_RRP.replace("\"amtAccepted\":200000000", "\"amtAccepted\":null"),
        DIRECT_RRP.replace(
            "\"securityType\":\"Agency\"",
            "\"securityType\":\"Treasury\"",
        ),
    ];
    for changed in corruptions {
        assert!(ProviderBatch::parse(feed, window(), changed.as_bytes(), None).is_err());
    }
}

#[test]
fn scheduled_check_recovers_the_same_slot_and_fences_the_old_attempt() {
    let mut history = MonitorHistory::new(Feed::EcbEstr);
    let start = date("2025-01-08T08:00:00Z");
    assert!(history.set_schedule(Some(0), start).is_err());
    assert!(history.set_schedule(Some(169), start).is_err());
    history.set_schedule(Some(6), start).unwrap();
    let old = history.claim_scheduled(start).unwrap();
    assert!(
        history
            .claim_scheduled(date("2025-01-08T08:01:59Z"))
            .is_none()
    );
    let saved = serde_json::to_vec(&history).unwrap();
    let mut recovered: MonitorHistory = serde_json::from_slice(&saved).unwrap();
    let delayed = date("2025-01-10T08:03:00Z");
    let retry = recovered.claim_scheduled(delayed).unwrap();
    assert_eq!(retry.due_at, old.due_at);
    assert_ne!(retry.started_at, old.started_at);
    assert!(!recovered.finish_scheduled(old, delayed).unwrap());
    assert!(recovered.finish_scheduled(retry, delayed).unwrap());
    assert!(!recovered.finish_scheduled(retry, delayed).unwrap());
    assert_eq!(
        recovered.schedule_view().unwrap().due_at,
        date("2025-01-10T14:03:00Z")
    );
    assert!(recovered.claim_scheduled(delayed).is_none());
    let next = recovered
        .claim_scheduled(date("2025-01-10T14:03:00Z"))
        .unwrap();
    recovered.set_schedule(None, next.started_at).unwrap();
    assert!(!recovered.finish_scheduled(next, next.started_at).unwrap());
    assert!(recovered.schedule_view().is_none());
}

#[test]
fn alert_history_records_each_fresh_breach_once_at_its_known_time() {
    let feed = Feed::EcbEstr;
    let mut history = MonitorHistory::new(feed);
    history
        .set_threshold(Some(Threshold {
            direction: Direction::AtOrAbove,
            amount: 3.08,
        }))
        .unwrap();
    record(&mut history, batch(feed, ECB), "2025-01-08");
    record(&mut history, batch(feed, ECB), "2025-01-09");
    let below = ECB.replace("3.1,A", "3.05,A");
    record(&mut history, batch(feed, &below), "2025-01-10");
    let above = ECB.replace("3.1,A", "3.2,A");
    record(&mut history, batch(feed, &above), "2025-01-11");
    history.set_threshold(None).unwrap();
    let recovered: MonitorHistory =
        serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
    assert!(
        recovered
            .as_of(date("2025-01-07"))
            .unwrap()
            .alerts
            .is_empty()
    );
    assert_eq!(recovered.as_of(date("2025-01-10")).unwrap().alerts.len(), 1);
    let view = recovered.as_of(date("2025-01-12")).unwrap();
    assert_eq!(view.threshold, None);
    assert_eq!(view.alerts.len(), 2);
    assert_eq!(view.alerts[1].raised_at, date("2025-01-11"));
    assert_eq!(view.alerts[1].value, 3.2);
    assert_eq!(view.alerts[1].revision, 3);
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
fn fdic_deposits_bind_the_bank_reporting_date_and_thousands_scale() {
    let feed = Feed::FdicChaseDeposits;
    let window = Window {
        from: date("2024-11-30").date_naive(),
        through: date("2026-11-30").date_naive(),
    };
    let request = public_request(feed, window).unwrap();
    assert_eq!(
        request.parameters["filters"],
        "CERT:628 AND REPDTE:[20241130 TO 20261130]"
    );
    let parse = |raw: &str| ProviderBatch::parse(feed, window, raw.as_bytes(), None);
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, parse(FDIC_DEPOSITS).unwrap(), "2026-11-30"),
        Some(8)
    );
    let view = history.as_of(date("2026-11-30")).unwrap();
    let latest = &view.observations.last().unwrap().observation;
    assert_eq!(latest.period, date("2026-09-30").date_naive());
    assert_eq!(latest.value, Some(2285.468));
    assert_eq!(latest.unit, Unit::UsdBillions);
    assert_eq!(latest.published_at, None);
    assert_eq!(view.freshness, Freshness::Fresh);

    for bad in [
        FDIC_DEPOSITS.replace("\"CERT\":628", "\"CERT\":620"),
        FDIC_DEPOSITS.replace("CERT,REPDTE,DEPDOM", "CERT,REPDTE,DEP"),
        FDIC_DEPOSITS.replace("\"total\":8", "\"total\":9"),
        FDIC_DEPOSITS.replace("20260630", "20260930"),
        FDIC_DEPOSITS.replace("20260930", "20260928"),
        FDIC_DEPOSITS.replace("2285468000", "-1"),
    ] {
        assert!(parse(&bad).is_err());
    }
    let missing = FDIC_DEPOSITS.replace("2285468000", "null");
    assert_eq!(
        record(&mut history, parse(&missing).unwrap(), "2026-12-01"),
        Some(1)
    );
    let checked = history.as_of(date("2026-12-01")).unwrap();
    assert_eq!(checked.observations.last().unwrap().observation.value, None);
}

#[test]
fn world_bank_credit_keeps_bank_scope_annual_periods_and_page_completeness() {
    let feed = Feed::WorldBankUsBankCredit;
    let window = Window {
        from: date("2016-11-30").date_naive(),
        through: date("2026-11-30").date_naive(),
    };
    let request = public_request(feed, window).unwrap();
    assert_eq!(request.parameters["date"], "2016:2026");
    assert_eq!(request.parameters["source"], "2");
    let parse = |raw: &str| ProviderBatch::parse(feed, window, raw.as_bytes(), None);
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(
            &mut history,
            parse(WORLD_BANK_CREDIT).unwrap(),
            "2026-11-30"
        ),
        Some(10)
    );
    let view = history.as_of(date("2026-11-30")).unwrap();
    let latest = &view.observations.last().unwrap().observation;
    assert_eq!(latest.period, date("2025-12-31").date_naive());
    assert!((latest.value.unwrap() - 44.5117051546902).abs() < 1e-12);
    assert_eq!(latest.unit, Unit::PercentOfGdp);
    assert_eq!(latest.published_at, None);
    assert_eq!(view.freshness, Freshness::Fresh);
    assert_eq!(
        history.as_of(date("2029-01-01")).unwrap().freshness,
        Freshness::Stale
    );
    for bad in [
        WORLD_BANK_CREDIT.replace("\"pages\":1", "\"pages\":2"),
        WORLD_BANK_CREDIT.replace("\"sourceid\":\"2\"", "\"sourceid\":\"99\""),
        WORLD_BANK_CREDIT.replace("FD.AST.PRVT.GD.ZS", "FS.AST.PRVT.GD.ZS"),
        WORLD_BANK_CREDIT.replace("(% of GDP)", "(current US$)"),
        WORLD_BANK_CREDIT.replace("\"USA\"", "\"GBR\""),
        WORLD_BANK_CREDIT.replace("\"2024\"", "\"2025\""),
        WORLD_BANK_CREDIT.replace("\"2016\"", "\"2015\""),
    ] {
        assert!(parse(&bad).is_err());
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
        ecb.record_failure(
            Refresh {
                started_at: failed_at,
                finished_at: failed_at,
                health: Health::Rejected,
                detail: "Synthetic metadata drift.".into(),
            },
            Some(window()),
        )
        .unwrap()
    );
    let bytes = serde_json::to_vec(&ecb).unwrap();
    let ecb: MonitorHistory = serde_json::from_slice(&bytes).unwrap();

    let early = ecb.as_of(date("2025-01-09")).unwrap();
    assert_eq!(early.observations[1].observation.value, Some(3.1));
    assert_eq!(early.observations[1].observation.revision, 1);
    assert_eq!(early.provider_checks.len(), 1);
    assert_eq!(early.latest_refresh.unwrap().health, Health::Available);
    let accepted = early.provider_checks[0].receipt.as_ref().unwrap();
    assert_eq!(
        accepted.response_sha256,
        beacon_core::sha256(ECB.as_bytes())
    );
    assert_eq!(
        (
            accepted.represented_periods,
            accepted.blank_periods,
            accepted.inserted
        ),
        (2, 0, 2)
    );
    let late = ecb.as_of(date("2025-01-20")).unwrap();
    assert_eq!(late.observations[1].observation.value, Some(3.05));
    assert_eq!(late.observations[1].observation.revision, 2);
    assert_eq!(late.observations[1].first_seen_at, date("2025-01-10"));
    assert_eq!(late.latest_refresh.unwrap().health, Health::Rejected);
    assert_eq!(late.provider_checks.len(), 4);
    let repeat = late.provider_checks[2].receipt.as_ref().unwrap();
    assert_eq!(
        repeat.response_sha256,
        beacon_core::sha256(changed.as_bytes())
    );
    assert_eq!(repeat.inserted, 0);
    assert_eq!(late.provider_checks[3].request_window, Some(window()));
    assert!(late.provider_checks[3].receipt.is_none());
    assert_eq!(late.freshness, Freshness::Stale);
    assert_eq!(
        bis.as_of(date("2025-01-20")).unwrap().freshness,
        Freshness::Fresh
    );
    assert!(early.input_digest.is_some() && late.input_digest.is_some());
    assert_ne!(early.input_digest, late.input_digest);
}

#[test]
fn restoring_the_previous_layout_keeps_its_one_known_check() {
    use beacon_core::backup::{Archive, State};

    let feed = Feed::EcbEstr;
    let first = "2025-01-08";
    let mut history = MonitorHistory::new(feed);
    record(&mut history, batch(feed, ECB), first);
    let current = history.as_of(date(first)).unwrap();
    let mut legacy = serde_json::to_value(history).unwrap();
    legacy.as_object_mut().unwrap().remove("provider_checks");
    legacy["refresh"] = serde_json::to_value(&current.latest_refresh).unwrap();
    let mut previous: MonitorHistory = serde_json::from_value(legacy.clone()).unwrap();
    assert_eq!(serde_json::to_value(&previous).unwrap(), legacy);
    assert_eq!(
        previous.as_of(date(first)).unwrap().latest_refresh,
        current.latest_refresh
    );
    assert_eq!(
        record(&mut previous, batch(feed, ECB), "2025-01-09"),
        Some(0)
    );
    let view = previous.as_of(date("2025-01-09")).unwrap();
    assert_eq!(view.provider_checks.len(), 2);
    assert_eq!(
        view.provider_checks[0].refresh,
        current.latest_refresh.unwrap()
    );
    assert!(view.provider_checks[0].receipt.is_none());
    assert_eq!(
        view.provider_checks[1].receipt.as_ref().unwrap().inserted,
        0
    );
    let mut bad = serde_json::to_value(previous).unwrap();
    bad["provider_checks"][1]["receipt"]["inserted"] = serde_json::json!(3);
    let state: State =
        serde_json::from_value(serde_json::json!({"datasets": [], "monitoring": [bad]})).unwrap();
    assert!(Archive::new(state, date("2025-01-09")).is_err());
}

#[test]
fn old_provider_checks_age_out_without_removing_certified_values() {
    let feed = Feed::EcbEstr;
    let first = date("2025-01-08");
    let mut history = MonitorHistory::new(feed);
    record(&mut history, batch(feed, ECB), "2025-01-08");
    for offset in 1..=512 {
        let at = first + chrono::TimeDelta::seconds(offset);
        assert!(
            history
                .record_failure(
                    Refresh {
                        started_at: at,
                        finished_at: at,
                        health: Health::Unavailable,
                        detail: "Fixture outage".into(),
                    },
                    Some(window())
                )
                .unwrap()
        );
    }
    let before = history.as_of(first).unwrap();
    assert!(before.latest_refresh.is_none());
    assert_eq!(before.observations.len(), 2);
    let current = history
        .as_of(first + chrono::TimeDelta::seconds(512))
        .unwrap();
    assert_eq!(current.provider_checks.len(), 512);
    assert_eq!(current.observations, before.observations);
    assert_eq!(
        current.provider_checks[0].refresh.started_at,
        first + chrono::TimeDelta::seconds(1)
    );
}

#[test]
fn historical_view_waits_for_certification_and_keeps_the_prior_revision() {
    let feed = Feed::EcbEstr;
    let mut history = MonitorHistory::new(feed);
    let first_started = date("2025-01-08T10:00:00Z");
    let first_seen = date("2025-01-08T10:00:01Z");
    let first_certified = date("2025-01-08T10:00:05Z");
    assert_eq!(
        history
            .accept(batch(feed, ECB), first_started, first_seen, first_certified)
            .unwrap(),
        Some(2)
    );
    let received_only = history.as_of(first_seen).unwrap();
    assert_eq!(received_only.freshness, Freshness::Unavailable);
    assert!(received_only.observations.is_empty());
    assert_eq!(received_only.input_digest, None);
    assert_eq!(received_only.latest_refresh, None);
    let first = history.as_of(first_certified).unwrap();
    assert_eq!(first.observations[1].observation.value, Some(3.1));
    assert_eq!(first.latest_refresh.unwrap().finished_at, first_certified);

    let changed = ECB.replace("3.1,A", "3.05,A");
    let received_later = date("2025-01-10T10:00:01Z");
    let certified_later = date("2025-01-10T10:00:05Z");
    assert_eq!(
        history
            .accept(
                batch(feed, &changed),
                received_later,
                received_later,
                certified_later
            )
            .unwrap(),
        Some(1)
    );
    let clock_went_back = date("2025-01-10T10:00:04Z");
    assert_eq!(
        history
            .accept(
                batch(feed, ECB),
                clock_went_back,
                clock_went_back,
                clock_went_back
            )
            .unwrap(),
        None
    );
    let recovered: MonitorHistory =
        serde_json::from_slice(&serde_json::to_vec(&history).unwrap()).unwrap();
    let before_revision = recovered.as_of(received_later).unwrap();
    assert_eq!(before_revision.observations[1].observation.value, Some(3.1));
    assert_eq!(before_revision.observations[1].observation.revision, 1);
    assert_eq!(
        before_revision.latest_refresh.unwrap().finished_at,
        first_certified
    );
    assert_eq!(before_revision.provider_checks.len(), 1);
    let after_revision = recovered.as_of(certified_later).unwrap();
    assert_eq!(after_revision.observations[1].observation.value, Some(3.05));
    assert_eq!(after_revision.observations[1].observation.revision, 2);
    assert_eq!(
        after_revision.latest_refresh.unwrap().finished_at,
        certified_later
    );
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

#[test]
fn cftc_treasury_reports_keep_the_contract_category_sign_and_position_date() {
    let source = include_str!("../../../fixtures/monitoring/cftc-treasury.json");
    let feed = Feed::CftcTreasuryNetShort;
    let window = Window {
        from: date("2026-11-03").date_naive(),
        through: date("2026-11-17").date_naive(),
    };
    let request = public_request(feed, window).unwrap();
    assert!(request.url.ends_with("/resource/gpe5-46if.json"));
    assert_eq!(request.parameters["$limit"], "64");
    assert_eq!(
        request.parameters["$where"],
        "cftc_contract_market_code='043602' AND report_date_as_yyyy_mm_dd between '2026-11-03T00:00:00' and '2026-11-17T23:59:59'"
    );
    let parse = |raw: &str| ProviderBatch::parse(feed, window, raw.as_bytes(), None);
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, parse(source).unwrap(), "2026-11-20"),
        Some(3)
    );
    let view = history.as_of(date("2026-11-20")).unwrap();
    let latest = &view.observations.last().unwrap().observation;
    assert_eq!(latest.period, window.through);
    assert_eq!(latest.value, Some(2_482_443.0));
    assert_eq!(latest.unit, Unit::Contracts);
    assert_eq!(latest.published_at, None);
    assert_eq!(view.freshness, Freshness::Fresh);
    assert!(
        history
            .as_of(date("2026-11-19"))
            .unwrap()
            .observations
            .is_empty()
    );

    let previous_header = source.replace("UST 10Y NOTE", "10-YEAR U.S. TREASURY NOTES");
    assert!(parse(&previous_header).is_ok());
    for bad in [
        source.replace("043602", "043601"),
        source.replace("CHICAGO BOARD OF TRADE", "OTHER EXCHANGE"),
        source.replace("261117043602F", "261117043602C"),
        source.replace("261117043602F", "261116043602F"),
        source.replace("2026-11-17T00", "2026-11-17T10"),
        source.replace("3022168", "999999999"),
        source.replace("539725", "-1"),
        source.replace("3022168", "3022168.1"),
    ] {
        assert!(parse(&bad).is_err());
    }
    let mut repeated: Vec<serde_json::Value> = serde_json::from_str(source).unwrap();
    repeated.push(repeated[0].clone());
    assert!(parse(&serde_json::to_string(&repeated).unwrap()).is_err());
    repeated.resize(64, repeated[0].clone());
    let capped = parse(&serde_json::to_string(&repeated).unwrap()).unwrap_err();
    assert!(capped.to_string().contains("row limit"));

    let net_long = source.replace("539725", "3500000");
    assert_eq!(
        record(&mut history, parse(&net_long).unwrap(), "2026-11-21"),
        Some(1)
    );
    let revised = history.as_of(date("2026-11-21")).unwrap();
    assert_eq!(
        revised.observations.last().unwrap().observation.value,
        Some(-477_832.0)
    );
    assert_eq!(revised.observations.last().unwrap().observation.revision, 2);
}

#[test]
fn imf_debt_uses_only_historical_us_years_in_the_requested_window() {
    let source = include_str!("../../../fixtures/monitoring/imf-household-debt.json");
    let feed = Feed::ImfUsHouseholdDebt;
    let window = Window {
        from: date("2021-12-31").date_naive(),
        through: date("2026-11-30").date_naive(),
    };
    let request = public_request(feed, window).unwrap();
    assert!(request.url.ends_with("/api/v2/HH_ALL"));
    assert!(request.parameters.is_empty());
    let parse = |raw: &str| ProviderBatch::parse(feed, window, raw.as_bytes(), None);
    let mut history = MonitorHistory::new(feed);
    assert_eq!(
        record(&mut history, parse(source).unwrap(), "2026-11-30"),
        Some(4)
    );
    let view = history.as_of(date("2026-11-30")).unwrap();
    assert_eq!(view.observations[0].observation.period, window.from);
    let latest = &view.observations.last().unwrap().observation;
    assert_eq!(latest.period, date("2024-12-31").date_naive());
    assert_eq!(latest.value, Some(71.399727));
    assert_eq!(latest.unit, Unit::PercentOfGdp);
    assert_eq!(latest.published_at, None);
    assert_eq!(view.freshness, Freshness::Fresh);
    assert!(
        history
            .as_of(date("2026-11-29"))
            .unwrap()
            .observations
            .is_empty()
    );
    for bad in [
        source.replace("HH_ALL", "NFC_ALL"),
        source.replace("Percent of GDP", "Billions of dollars"),
        source.replace("Global Debt Database", "World Economic Outlook"),
        source.replace("\"GDD\"", "\"WEO\""),
        source.replace("\"USA\"", "\"CAN\""),
        source.replace("\"2022\"", "\"2023\""),
        source.replace("73.873465", "-1"),
        source.replace("\"projection-year\": 2024", "\"projection-year\": \"2024\""),
    ] {
        assert!(parse(&bad).is_err());
    }
    let projection = source.replace(r#""2024": 71.399727"#, r#""2024": 71.399727, "2025": 100"#);
    assert_eq!(
        record(&mut history, parse(&projection).unwrap(), "2026-12-01"),
        Some(0)
    );
    let missing = source.replace("71.399727", "null");
    assert_eq!(
        record(&mut history, parse(&missing).unwrap(), "2026-12-02"),
        Some(1)
    );
    let revised = history.as_of(date("2026-12-02")).unwrap();
    assert_eq!(revised.observations.last().unwrap().observation.value, None);
}

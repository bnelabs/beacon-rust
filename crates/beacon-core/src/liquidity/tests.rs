use super::*;
use chrono::{Days, Utc};
use std::fmt::Write as _;

const STERLING_HEADER: &str = "DATE,IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR";

#[test]
fn sterling_contract_keeps_published_values_and_separate_receipts() {
    let raw = format!(
        "{STERLING_HEADER}\n27 Sep 2022,2.189,2.16,2.18,2.2,2.21,58122,2.25\n28 Sep 2022,2.1891,2.16,2.18,2.2,2.21,56229,2.25\n"
    );
    let selection = Selection {
        markets: vec![Market::UnitedKingdom],
        from: date(2022, 9, 28),
        through: date(2022, 9, 28),
    };
    let plan = plan(&selection).unwrap();
    let part = plan[0].part;
    assert_eq!(part.source, Source::Sterling);
    assert!(
        plan[0]
            .url
            .contains("SeriesCodes=IUDSOIA,IUDZLS6,IUDZLS7,IUDZLS8,IUDZLS9,IUDZLT2,IUDBEDR")
    );
    let original = crate::parse_cutoff("2022-10-03").unwrap();
    let here = crate::parse_cutoff("2022-10-04").unwrap();
    assert!(Batch::collect(part, raw.as_bytes(), here).is_err());
    let receipt = PublishedCopy {
        from: date(2022, 9, 27),
        through: date(2022, 9, 28),
        retrieved_at: original,
    };
    let checksum = crate::sha256(raw.as_bytes());
    let accepted =
        Batch::collect_sterling_copy(part, raw.as_bytes(), &checksum, receipt.clone(), here)
            .unwrap();
    assert_eq!(accepted.observations.len(), 7);
    assert_eq!(accepted.retrieved_at, here);
    assert_eq!(accepted.published_copy.unwrap().retrieved_at, original);
    assert_eq!(accepted.observations[0].value, Some(2.1891));
    assert_eq!(accepted.observations[5].value, Some(56_229.0));
    assert!(
        Batch::collect_sterling_copy(
            part,
            raw.as_bytes(),
            &checksum,
            receipt.clone(),
            original - chrono::Duration::days(1)
        )
        .is_err()
    );
    assert!(
        Batch::collect_sterling_copy(part, raw.as_bytes(), &"0".repeat(64), receipt, here).is_err()
    );
    let bad_header = raw.replace("IUDZLS9", "IUDZLS8");
    assert!(Batch::collect(part, bad_header.as_bytes(), here).is_err());
}

#[test]
fn sterling_marks_missing_or_crossed_rates_and_checks_volume_units() {
    let raw = format!(
        "{STERLING_HEADER}\n27 Sep 2022,2.189,2.17,2.16,2.2,2.21,58122,2.25\n28 Sep 2022,2.1891,2.16,,2.2,2.21,56229,2.25\n"
    );
    let part = Part {
        source: Source::Sterling,
        from: date(2022, 9, 27),
        through: date(2022, 9, 28),
    };
    let batch = Batch::collect(part, raw.as_bytes(), Utc::now()).unwrap();
    let history = prepare_market(Market::UnitedKingdom, &[batch]);
    assert_eq!(history.withheld_fields, 1);
    assert_eq!(history.excluded[0].reason, ExclusionReason::UnorderedRates);
    assert_eq!(history.excluded[1].missing, [Signal::SoniaP25]);
    let scaled = raw.replace("58122", "58.122");
    assert!(Batch::collect(part, scaled.as_bytes(), Utc::now()).is_err());
}

#[test]
fn sterling_contingency_zeros_are_retained_and_excluded_from_the_model() {
    let day = date(2023, 2, 10);
    let part = Part {
        source: Source::Sterling,
        from: day,
        through: day,
    };
    let raw = format!("{STERLING_HEADER}\n10 Feb 2023,3.927,0,0,0,0,0,4\n");
    let batch = Batch::collect(part, raw.as_bytes(), Utc::now()).unwrap();
    assert_eq!(batch.observations[0].value, Some(3.927));
    assert_eq!(batch.observations[5].value, Some(0.0));
    let history = prepare_market(Market::UnitedKingdom, &[batch]);
    assert_eq!(history.withheld_fields, 5);
    assert_eq!(history.excluded[0].reason, ExclusionReason::Contingency);
    assert_eq!(history.excluded[0].missing.len(), 5);
    assert!(history.ready.is_empty());
}

#[test]
fn provider_parts_pin_period_and_identity() {
    let market = Market::Us;
    let selection = Selection {
        from: date(2018, 4, 3),
        through: date(2019, 1, 2),
        markets: vec![market],
    };
    let requests = plan(&selection).unwrap();
    assert_eq!(requests.len(), 5);
    assert!(
        requests[0]
            .url
            .ends_with("startDate=04/03/2018&endDate=06/30/2018&type=all")
    );
    let raw = br#"{"refRates":[{"effectiveDate":"2018-04-03","type":"SOFR","percentRate":2,"percentPercentile25":1.5,"percentPercentile99":3,"volumeInBillions":10}]}"#;
    let batch = Batch::collect(requests[0].part, raw, Utc::now()).unwrap();
    assert_eq!(batch.observations.len(), 3);
    assert_eq!(batch.observations[1].value, Some(1.5));
    assert_eq!(batch.raw_sha256, crate::sha256(raw));
    assert!(Batch::collect(requests[1].part, raw, Utc::now()).is_err());
    assert!(Batch::collect(requests[2].part, raw, Utc::now()).is_err());
    assert!(
        Report::fit(Input {
            selection,
            batches: vec![batch],
            repo_balances: None,
            requested_coverage: None,
        })
        .is_err()
    );
}

#[test]
fn ecb_policy_units_are_checked_and_missing_fields_are_visible() {
    let selection = Selection {
        from: date(2023, 3, 6),
        through: date(2023, 3, 7),
        markets: vec![Market::EuroArea],
    };
    let requests = plan(&selection).unwrap();
    let funding = b"KEY,TIME_PERIOD,OBS_VALUE,OBS_STATUS,CONF_STATUS,UNIT_MEASURE,UNIT_MULT\nEST.B.EU000A2X2A25.WT,2023-03-06,2.405,A,F,PC,0\nEST.B.EU000A2X2A25.WT,2023-03-07,2.405,P,F,PC,0\n";
    let policy = b"KEY,TIME_PERIOD,OBS_VALUE,OBS_STATUS,OBS_CONF,UNIT,UNIT_MULT\nFM.D.U2.EUR.4F.KR.DFR.LEV,2023-03-06,2.5,A,F,PCPA,0\n";
    let now = Utc::now();
    let funding = Batch::collect(requests[0].part, funding, now).unwrap();
    let invalid_policy = b"KEY,TIME_PERIOD,OBS_VALUE,OBS_STATUS,OBS_CONF,UNIT,UNIT_MULT\nFM.D.U2.EUR.4F.KR.DFR.LEV,2023-03-06,2.5,A,F,EUR,0\n";
    assert!(Batch::collect(requests[1].part, invalid_policy, now).is_err());
    let policy = Batch::collect(requests[1].part, policy, now).unwrap();
    let report = Report::fit(Input {
        selection,
        batches: vec![funding, policy],
        repo_balances: None,
        requested_coverage: None,
    })
    .unwrap();
    let market = &report.markets[0];
    assert_eq!(market.withheld_fields, 1);
    assert_eq!(market.excluded.len(), 2);
    assert!(!market.excluded[0].missing.contains(&Signal::EcbDeposit));
    assert!(market.excluded[1].missing.contains(&Signal::EcbDeposit));
    assert_eq!(report.replay().unwrap(), report);
    let old = Report::fit_for_recipe(report.input.clone(), DAILY_RECIPE).unwrap();
    let saved = serde_json::to_string(&old).unwrap();
    assert!(!saved.contains("\"patterns\""));
    assert_eq!(
        serde_json::from_str::<Report>(&saved)
            .unwrap()
            .replay()
            .unwrap(),
        old
    );
    let prior_patterns = Report::fit_for_recipe(report.input.clone(), PATTERN_RECIPE).unwrap();
    let saved = serde_json::to_string(&prior_patterns).unwrap();
    assert!(saved.contains("\"patterns\""));
    assert!(!saved.contains("\"isolation\""));
    assert_eq!(
        serde_json::from_str::<Report>(&saved)
            .unwrap()
            .replay()
            .unwrap(),
        prior_patterns
    );
    let mut tampered = report;
    tampered.markets[0].withheld_fields = 0;
    assert!(tampered.replay().is_err());
}

#[test]
fn pattern_keeps_prior_stress_in_view_without_using_later_data_or_crossing_a_gap() {
    let start = date(2022, 1, 1);
    let mut days: Vec<_> = (0..350_u64)
        .map(|index| SessionValues {
            day: start.checked_add_days(Days::new(index)).unwrap(),
            values: vec![0.0, (index % 2) as f64, 0.0, 5.0, 10.0],
        })
        .collect();
    let features = features(Market::EuroArea);
    let (before, forest_before) = patterns::review(
        &features,
        &days[..340],
        &[],
        &walk_forward(&features, &days[..340]).0,
        true,
    );
    days[340].values[2] = -50.0;
    days[341].values[3] = 3.0;
    let fits = walk_forward(&features, &days).0;
    let (after, forest_after) = patterns::review(&features, &days, &[], &fits, true);
    assert_eq!(before.scores, after.scores[..before.scores.len()]);
    let forest_before = forest_before.unwrap();
    let forest_after = forest_after.unwrap();
    assert_eq!(
        forest_before.scores,
        forest_after.scores[..forest_before.scores.len()]
    );
    assert_eq!(
        forest_before.alert_levels,
        forest_after.alert_levels[..forest_before.alert_levels.len()]
    );
    let shock = after.on(days[342].day).unwrap();
    let fit = &after.fits[shock.fit];
    assert_eq!(shock.days, [days[340].day, days[341].day, days[342].day]);
    assert!(fit.calibration_through < shock.days[0]);
    assert!(shock.alert && !shock.single_day_alert);
    assert_eq!(shock.single_day_score, 0.0);

    let gap = Exclusion {
        day: days[341].day,
        reason: ExclusionReason::Missing,
        missing: vec![Signal::Estr],
    };
    days.remove(341);
    let (with_gap, forest_with_gap) = patterns::review(
        &features,
        &days,
        &[gap],
        &walk_forward(&features, &days).0,
        true,
    );
    let forest_with_gap = forest_with_gap.unwrap();
    assert!(with_gap.on(shock.day()).is_none());
    assert!(with_gap.on(days[343].day).is_some());
    assert!(forest_with_gap.on(shock.day()).is_none());
    assert!(forest_with_gap.on(days[343].day).is_some());
}

#[test]
fn held_out_jump_in_several_signals_requires_no_change_in_the_main_spread() {
    let start = date(2022, 1, 1);
    let mut days: Vec<_> = (0..350_u64)
        .map(|index| SessionValues {
            day: start.checked_add_days(Days::new(index)).unwrap(),
            values: vec![
                ((index % 13) as f64) / 10.0,
                ((index % 11) as f64) / 10.0,
                ((index % 5) as f64) / 10.0,
                5.0,
                10.0,
            ],
        })
        .collect();
    let fit = features(Market::EuroArea);
    let (known_fits, known_sessions) = walk_forward(&fit, &days[..340]);
    days[342].values[2] = -70.0;
    days[342].values[3] = 2.0;
    let (fits, sessions) = walk_forward(&fit, &days);
    assert_eq!(known_sessions, sessions[..known_sessions.len()]);
    for (earlier, later) in known_fits.iter().zip(fits.iter()) {
        assert_eq!(earlier.threshold, later.threshold);
        assert_eq!(earlier.calibration_through, later.calibration_through);
        assert!(later.training_through < later.calibration_from);
        assert!(later.calibration_through < later.first_score);
    }
    let shock = sessions
        .iter()
        .find(|session| session.day == days[342].day)
        .unwrap();
    assert!(shock.alert);
    assert!(!shock.spread_only_alert);
}

#[test]
fn nyfed_can_withhold_percentiles_while_publishing_the_median_and_volume() {
    let selection = Selection {
        from: date(2019, 5, 31),
        through: date(2019, 5, 31),
        markets: vec![Market::Us],
    };
    let requests = plan(&selection).unwrap();
    // The provider's readout for this day includes footnote 2 and withholds the spread.
    let raw = br#"{"refRates":[{"effectiveDate":"2019-05-31","type":"SOFR","percentRate":2.49,"percentPercentile25":"NA","percentPercentile99":"NA","volumeInBillions":1136,"footnoteId":2}]}"#;
    let batch = Batch::collect(requests[0].part, raw, Utc::now()).unwrap();
    assert_eq!(batch.observations[0].value, Some(2.49));
    assert_eq!(batch.observations[1].value, None);
    assert_eq!(batch.observations[2].value, Some(1136.0));
}

#[test]
fn shock_rescores_the_held_out_pattern_with_the_original_alert_level() {
    let selection = Selection {
        from: date(2022, 1, 1),
        through: date(2023, 11, 30),
        markets: vec![Market::UnitedKingdom],
    };
    let mut raw = format!("{STERLING_HEADER}\n");
    for (index, day) in selection
        .from
        .iter_days()
        .take_while(|&day| day <= selection.through)
        .enumerate()
    {
        if matches!(day.weekday(), chrono::Weekday::Sat | chrono::Weekday::Sun) {
            continue;
        }
        let rate = 2.0 + (index % 13) as f64 / 100.0;
        let volume = 60_000 + index % 11 * 100;
        writeln!(
            raw,
            "{},{rate},1.80,1.95,2.15,2.30,{volume},2.00",
            day.format("%d %b %Y")
        )
        .unwrap();
    }
    let part = plan(&selection).unwrap()[0].part;
    let input = Input {
        selection,
        batches: vec![
            Batch::collect(
                part,
                raw.as_bytes(),
                crate::parse_cutoff("2023-12-04").unwrap(),
            )
            .unwrap(),
        ],
        repo_balances: None,
        requested_coverage: None,
    };
    let report = Report::fit(input.clone()).unwrap();
    let forest = report.markets[0].isolation.as_ref().unwrap();
    let observed = forest.scores.last().unwrap();
    let settings = shock::Settings {
        market: Market::UnitedKingdom,
        day: observed.day,
        widening_bps: 0.0,
        volume_drop_percent: 0.0,
        duration: shock::Duration::LastSession,
    };
    let unchanged = shock::evaluate(&input, settings).unwrap();
    assert_eq!(unchanged.observed.score, observed.score);
    assert_eq!(unchanged.observed.alert, observed.alert);
    assert_eq!(unchanged.alert_above, forest.alert_levels[observed.fit]);
    assert_eq!(unchanged.combined, unchanged.observed);
    assert_eq!(unchanged.input_sha256, report.input_sha256);

    let changed_settings = shock::Settings {
        widening_bps: 100.0,
        volume_drop_percent: 100.0,
        duration: shock::Duration::AllThree,
        ..settings
    };
    let changed = shock::evaluate(&input, changed_settings).unwrap();
    assert_eq!(changed.observed, unchanged.observed);
    assert_eq!(changed.alert_above, unchanged.alert_above);
    assert!(changed.training_through < changed.calibration_through);
    assert!(changed.calibration_through < changed.days[0]);
    assert_eq!(changed.changes.len(), 3);
    for change in &changed.changes {
        assert_eq!(change.volume_after_vs_median_percent, -100.0);
        assert!((change.premium_after_bps - change.premium_before_bps - 100.0).abs() < 1e-9);
    }
    assert_ne!(changed.rates_only.score, changed.volume_only.score);
    assert_ne!(changed.combined.score, changed.observed.score);
    let mut later = input.clone();
    let target = date(2023, 10, 2);
    let request = shock::Settings {
        day: target,
        ..changed_settings
    };
    let initial = shock::evaluate(&input, request).unwrap();
    for row in &mut later.batches[0].observations {
        if row.day > target && row.signal == Signal::SoniaVolume {
            row.value = Some(70_000.0);
        }
    }
    let mut after_later_revision = shock::evaluate(&later, request).unwrap();
    assert_ne!(after_later_revision.input_sha256, initial.input_sha256);
    after_later_revision.input_sha256 = initial.input_sha256.clone();
    assert_eq!(after_later_revision, initial);
    assert!(
        shock::evaluate(
            &input,
            shock::Settings {
                volume_drop_percent: 101.0,
                ..settings
            }
        )
        .is_err()
    );
    assert!(
        shock::evaluate(
            &input,
            shock::Settings {
                day: date(2022, 1, 3),
                ..settings
            }
        )
        .is_err()
    );
}

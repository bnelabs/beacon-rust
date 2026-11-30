use std::collections::BTreeMap;

use beacon_core::{Assumptions, DataKind, Run, Unit, parse_cutoff, study};
use chrono::NaiveDate;

#[test]
fn the_study_preserves_the_public_claims_and_declares_its_cash_assumption() {
    let day = parse_cutoff(study::KNOWN_BY).unwrap();
    let dataset = study::dataset().unwrap();
    let unavailable = dataset.as_of(parse_cutoff("2026-11-29").unwrap());
    assert!(unavailable.network.is_none() && unavailable.observations.is_empty());
    let inputs = dataset.as_of(day);
    assert_eq!(inputs.manifest.data_kind, DataKind::Estimated);
    assert_eq!(inputs.manifest.network.unit, Unit::Usd);
    assert_eq!(inputs.manifest.network.institutions.len(), 10);
    let version = inputs.network.as_ref().unwrap();
    assert_eq!(
        version.data.period,
        NaiveDate::from_ymd_opt(2023, 3, 31).unwrap()
    );
    assert!(version.data.published_at.is_none());
    assert_eq!(version.data.liabilities.len(), 90);

    let mut original = csv::Reader::from_reader(
        include_bytes!("../../../examples/bis-march-2023/bis-claims.csv").as_slice(),
    );
    let mut claims = BTreeMap::new();
    for record in original.records() {
        let row = record.unwrap();
        assert_eq!(
            [
                &row[0], &row[1], &row[2], &row[4], &row[5], &row[6], &row[7], &row[8], &row[9],
                &row[10], &row[12], &row[15], &row[16], &row[23], &row[24]
            ],
            [
                "BIS:WS_CBS_PUB(1.0)",
                "Q",
                "S",
                "4R",
                "U",
                "C",
                "A",
                "A",
                "TO1",
                "B",
                "2023-Q1",
                "USD",
                "6",
                "A",
                "F"
            ]
        );
        let dollars = (row[13].parse::<f64>().unwrap() * 1_000_000.0).round();
        assert!(dollars > 0.0);
        assert!(
            claims
                .insert((row[11].to_owned(), row[3].to_owned()), dollars)
                .is_none()
        );
    }
    let mut total = 0.0;
    for claim in &version.data.liabilities {
        assert_eq!(
            claims.remove(&(claim.debtor.clone(), claim.creditor.clone())),
            Some(claim.amount)
        );
        total += claim.amount;
    }
    assert!(claims.is_empty());
    assert_eq!(total, 1_538_519_738_000.0);
    assert_eq!(
        inputs.observations[0].data.value,
        Some(total / 1_000_000_000.0)
    );

    for cash in &version.data.endowments {
        let owed: f64 = version
            .data
            .liabilities
            .iter()
            .filter(|claim| claim.debtor == cash.institution)
            .map(|claim| claim.amount)
            .sum();
        let incoming: f64 = version
            .data
            .liabilities
            .iter()
            .filter(|claim| claim.creditor == cash.institution)
            .map(|claim| claim.amount)
            .sum();
        assert_eq!(
            cash.amount,
            ((owed - incoming).max(0.0) + 0.02 * owed).round()
        );
    }
}

#[test]
fn the_funding_shock_changes_cash_and_replays_on_the_same_claims() {
    let inputs = study::dataset()
        .unwrap()
        .as_of(parse_cutoff(study::KNOWN_BY).unwrap());
    let baseline = Run::new(inputs.clone(), Assumptions::default()).unwrap();
    let freeze = Run::new(inputs, study::funding_freeze()).unwrap();
    assert_eq!(baseline.certificate, freeze.certificate);
    assert_ne!(baseline.scenario_digest, freeze.scenario_digest);
    assert_eq!(baseline.result.total_shortfall, 0.0);
    assert!(freeze.result.converged && freeze.result.residual_max_abs < 0.001);
    assert!((freeze.result.total_shortfall - 154_716_190_469.914_18).abs() < 0.01);
    assert_eq!(
        freeze
            .result
            .institutions
            .iter()
            .filter(|row| row.defaulted)
            .count(),
        8
    );
    assert_eq!(
        freeze
            .result
            .institutions
            .iter()
            .find(|row| row.institution == study::SHOCKED_SYSTEM)
            .unwrap()
            .endowment,
        0.0
    );
    assert_eq!(freeze.clone().replay().unwrap(), freeze);
}

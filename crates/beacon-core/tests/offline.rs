use beacon_core::{Assumptions, Batch, Dataset, EndowmentOverride, Run, parse_cutoff};

const MANIFEST: &str = include_str!("../../../fixtures/three-bank/manifest.json");
const OBSERVATIONS: &str = include_str!("../../../fixtures/three-bank/observations.csv");
const EXPOSURES: &str = include_str!("../../../fixtures/three-bank/exposures.csv");

fn batch(manifest: &str, observations: &str, exposures: &str) -> beacon_core::Result<Batch> {
    Batch::parse(
        manifest.as_bytes(),
        observations.as_bytes(),
        exposures.as_bytes(),
    )
}

fn example(day: &str) -> Run {
    let vintage = Dataset::example()
        .unwrap()
        .as_of(parse_cutoff(day).unwrap());
    Run::new(vintage, Assumptions::default()).unwrap()
}

#[test]
fn three_bank_result_matches_hand_calculation() {
    let run = example("2025-01-06");
    let results = &run.result;
    let rows = &results.institutions;
    assert_eq!(
        rows.iter().map(|row| row.paid).collect::<Vec<_>>(),
        [5.0, 0.0, 6.0]
    );
    assert_eq!(
        rows.iter().map(|row| row.shortfall).collect::<Vec<_>>(),
        [5.0, 0.0, 9.0]
    );
    assert_eq!(
        rows.iter().map(|row| row.received).collect::<Vec<_>>(),
        [4.0, 7.0, 0.0]
    );
    assert_eq!(
        rows.iter().map(|row| row.creditor_loss).collect::<Vec<_>>(),
        [6.0, 8.0, 0.0]
    );
    assert_eq!(
        rows.iter().map(|row| row.defaulted).collect::<Vec<_>>(),
        [true, false, true]
    );
    assert_eq!(
        rows.iter()
            .map(|row| row.first_default_iteration)
            .collect::<Vec<_>>(),
        [Some(2), None, Some(1)]
    );
    assert_eq!(results.total_shortfall, 14.0);
    assert_eq!(results.residual_max_abs, 0.0);
    assert!(results.converged);
    assert_eq!(results.iterations, 3);
}

#[test]
fn late_revision_only_appears_after_local_receipt() {
    let early = example("2025-01-06");
    let late = example("2025-01-09");
    for (run, expected_revision, expected_rate) in [(&early, 1, 2.75), (&late, 2, 3.125)] {
        let obs = &run.inputs.observations;
        assert_eq!(obs.len(), 2);
        assert_eq!(obs[0].data.value, Some(-0.25));
        assert_eq!(obs[1].data.revision, expected_revision);
        assert_eq!(obs[1].data.value, Some(expected_rate));
        assert_eq!(
            run.inputs.network.as_ref().unwrap().data.revision,
            expected_revision
        );
    }
    assert_eq!(late.result.total_shortfall, 4.0);
    assert_ne!(
        early.certificate.input_digest,
        late.certificate.input_digest
    );
}

#[test]
fn repeat_import_preserves_receipts_and_certificate() {
    let first_seen = parse_cutoff("2025-01-08T10:00:00Z").unwrap();
    let certified = parse_cutoff("2025-01-08T10:00:01Z").unwrap();
    let repeated = parse_cutoff("2025-01-09T10:00:00Z").unwrap();
    let data = batch(MANIFEST, OBSERVATIONS, EXPOSURES).unwrap();
    let (dataset, summary) = Dataset::import(None, data, first_seen, certified).unwrap();
    assert_eq!(summary.inserted_observations, 3);
    assert_eq!(summary.inserted_network_editions, 2);
    let original = dataset.as_of(repeated);
    let data = batch(MANIFEST, OBSERVATIONS, EXPOSURES).unwrap();
    let (dataset, summary) = Dataset::import(Some(dataset), data, repeated, repeated).unwrap();
    assert!(!summary.inserted());
    assert_eq!(summary.already_present, 5);
    let current = dataset.as_of(repeated);
    assert_eq!(current, original);
    assert_eq!(current.certify().unwrap(), original.certify().unwrap());
    let receipt = current.network.unwrap().receipt;
    assert_eq!(receipt.first_seen_at, first_seen);
    assert_eq!(receipt.certified_at, certified);
}

#[test]
fn future_publication_is_gated_and_unknown_time_remains_unknown() {
    let observations = concat!(
        "provider,series_key,period,revision,published_at,unit,value\n",
        "BEACON,EXAMPLE.SHORT_RATE,2024-12-31,1,,percent,2.75\n",
        "BEACON,EXAMPLE.SHORT_RATE,2024-12-31,2,2025-01-09T09:00:00Z,percent,\n",
    );
    let received = parse_cutoff("2025-01-03T10:00:00Z").unwrap();
    let data = batch(MANIFEST, observations, EXPOSURES).unwrap();
    let (dataset, _) = Dataset::import(None, data, received, received).unwrap();
    let view = dataset.as_of(parse_cutoff("2025-01-09T10:59:59+02:00").unwrap());
    assert_eq!(view.observations[0].data.value, Some(2.75));
    assert_eq!(view.observations[0].data.published_at, None);
    let view = dataset.as_of(parse_cutoff("2025-01-09T11:00:00+02:00").unwrap());
    assert_eq!(view.observations[0].data.revision, 2);
    assert_eq!(view.observations[0].data.value, None);
}

#[test]
fn unsafe_inputs_are_refused_at_certification() {
    let units = EXPOSURES.replacen(",USD,", ",EUR,", 1);
    let unknown_unit = OBSERVATIONS.replacen(",percent,", ",unknown,", 1);
    let mismatched_unit = OBSERVATIONS.replacen(",percent,", ",basis_points,", 1);
    let orientation = MANIFEST.replace("debtor_to_creditor", "source_to_target");
    let missing_debtor = EXPOSURES.replace(",USD,C,A,,10", ",USD,,A,,10");
    let missing_endowment = EXPOSURES
        .lines()
        .filter(|line| !line.ends_with(",B,0"))
        .collect::<Vec<_>>()
        .join("\n");
    for (manifest, observations, exposures, error) in [
        (MANIFEST, OBSERVATIONS, units.as_str(), "Exposure unit"),
        (
            MANIFEST,
            unknown_unit.as_str(),
            EXPOSURES,
            "unknown variant",
        ),
        (
            MANIFEST,
            mismatched_unit.as_str(),
            EXPOSURES,
            "Expected percent",
        ),
        (
            orientation.as_str(),
            OBSERVATIONS,
            EXPOSURES,
            "debtor_to_creditor",
        ),
        (
            MANIFEST,
            OBSERVATIONS,
            missing_debtor.as_str(),
            "Ambiguous exposure",
        ),
        (
            MANIFEST,
            OBSERVATIONS,
            missing_endowment.as_str(),
            "Missing endowment for B",
        ),
    ] {
        let err = batch(manifest, observations, exposures).unwrap_err();
        assert!(err.to_string().contains(error), "{err}");
    }
}

#[test]
fn replay_binds_the_inputs_assumptions_and_result() {
    let plain = example("2025-01-06");
    let stressed = Run::new(
        plain.inputs.clone(),
        Assumptions {
            endowment_override: Some(EndowmentOverride {
                institution: "C".into(),
                amount: 0.0,
            }),
        },
    )
    .unwrap();
    assert_ne!(plain.scenario_digest, stressed.scenario_digest);
    assert_eq!(plain.certificate, stressed.certificate);
    assert_eq!(stressed.result.total_shortfall, 24.0);
    let bytes = serde_json::to_vec(&stressed).unwrap();
    let parsed: Run = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(parsed.replay().unwrap(), stressed);
    let mut altered = stressed;
    altered.inputs.network.as_mut().unwrap().data.liabilities[0].amount += 1.0;
    assert!(altered.replay().is_err());
}

// Same liabilities and endowments as the two-bank greatest-fixed-point case
// in BEACON 6.2.4 backend/tests/test_clearing.py.
#[test]
fn zero_endowment_ring_clears_at_greatest_fixed_point() {
    let manifest = MANIFEST.replace("\"A\", \"B\", \"C\"", "\"A\", \"B\"");
    let exposures = concat!(
        "kind,period,revision,published_at,unit,debtor,creditor,institution,amount\n",
        "endowment,2024-12-31,1,,USD,,,A,0\n",
        "endowment,2024-12-31,1,,USD,,,B,0\n",
        "liability,2024-12-31,1,,USD,A,B,,20\n",
        "liability,2024-12-31,1,,USD,B,A,,20\n",
    );
    let received = parse_cutoff("2025-01-03").unwrap();
    let batch = batch(&manifest, OBSERVATIONS, exposures).unwrap();
    let (data, _) = Dataset::import(None, batch, received, received).unwrap();
    let run = Run::new(data.as_of(received), Assumptions::default()).unwrap();
    assert_eq!(run.result.total_paid, 40.0);
    assert_eq!(run.result.total_shortfall, 0.0);
    assert!(run.result.converged && run.result.institutions.iter().all(|row| !row.defaulted));
}

use beacon_core::layered::{DefaultCause, LayeredInput, LayeredRun, Settings};
use beacon_core::{Endowment, Liability};

fn example() -> LayeredInput {
    LayeredInput::example().unwrap()
}

#[test]
fn senior_tiers_clear_before_junior_and_equal_ranks_pay_pro_rata() {
    let result = LayeredRun::new(example(), Settings::default())
        .unwrap()
        .result;
    let payments: Vec<_> = result
        .layers
        .iter()
        .map(|layer| {
            (
                layer.id.as_str(),
                layer
                    .payments
                    .iter()
                    .map(|row| row.paid)
                    .collect::<Vec<_>>(),
            )
        })
        .collect();
    assert_eq!(
        payments,
        [
            ("margin", vec![2.0, 0.0, 0.0]),
            ("secured", vec![4.0, 0.0, 0.0]),
            ("unsecured", vec![0.0, 4.0, 0.0]),
        ]
    );
    assert_eq!(result.total_nominal, 22.0);
    assert_eq!(result.total_paid, 10.0);
    assert_eq!(result.total_shortfall, 12.0);
    assert!(result.converged);
    assert_eq!(result.residual_max_abs, 0.0);
    assert_eq!(result.iterations, 3);
    assert_eq!(
        result.institutions[0].default_cause,
        Some(DefaultCause::Insolvency)
    );
    assert_eq!(result.institutions[0].first_default_iteration, Some(1));
    assert_eq!(
        result.institutions[1].default_cause,
        Some(DefaultCause::Illiquidity)
    );
    assert_eq!(result.institutions[1].first_default_iteration, Some(2));
    assert_eq!(result.institutions[2].default_cause, None);
    assert_eq!(result.institutions[2].received, 6.0);
    assert_eq!(
        result
            .institutions
            .iter()
            .map(|r| r.creditor_loss)
            .sum::<f64>(),
        result.total_shortfall
    );
}

#[test]
fn declaration_order_does_not_change_replay_or_digest() {
    let baseline = LayeredRun::new(example(), Settings::default()).unwrap();
    let mut shuffled = example();
    shuffled.endowments.reverse();
    shuffled.layers.reverse();
    shuffled
        .layers
        .iter_mut()
        .for_each(|layer| layer.liabilities.reverse());
    assert_eq!(
        LayeredRun::new(shuffled, Settings::default()).unwrap(),
        baseline
    );

    let bytes = serde_json::to_vec(&baseline).unwrap();
    let decoded: LayeredRun = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.replay().unwrap(), baseline);
    let mut modified = baseline;
    modified.result.total_paid += 1.0;
    assert!(modified.replay().is_err());
}

#[test]
fn residual_reports_an_iteration_cap_and_unfunded_ring_selects_full_payments() {
    let partial = Settings {
        max_iterations: 1,
        ..Settings::default()
    };
    let result = LayeredRun::new(example(), partial).unwrap().result;
    assert!(!result.converged);
    assert_eq!(result.iterations, 1);
    assert_eq!(result.residual_max_abs, 2.0);

    let mut ring = example();
    ring.endowments = ["A", "B"]
        .into_iter()
        .map(|institution| Endowment {
            institution: institution.to_owned(),
            amount: 0.0,
        })
        .collect();
    ring.layers.truncate(2);
    ring.layers[0].liabilities = vec![Liability {
        debtor: "A".into(),
        creditor: "B".into(),
        amount: 20.0,
    }];
    ring.layers[1].liabilities = vec![Liability {
        debtor: "B".into(),
        creditor: "A".into(),
        amount: 20.0,
    }];
    let result = LayeredRun::new(ring, Settings::default()).unwrap().result;
    assert!(result.converged);
    assert_eq!(result.total_paid, 40.0);
    assert_eq!(result.total_shortfall, 0.0);
}

#[test]
fn invalid_or_ambiguous_inputs_are_refused_before_clearing() {
    let mut missing = example();
    missing.endowments.pop();
    assert!(
        LayeredRun::new(missing, Settings::default())
            .unwrap_err()
            .to_string()
            .contains("debtor or creditor")
    );

    let mut duplicate = example();
    duplicate.layers.push(duplicate.layers[0].clone());
    assert!(
        LayeredRun::new(duplicate, Settings::default())
            .unwrap_err()
            .to_string()
            .contains("Duplicate layer")
    );

    let mut negative = example();
    negative.layers[0].liabilities[0].amount = -1.0;
    assert!(
        LayeredRun::new(negative, Settings::default())
            .unwrap_err()
            .to_string()
            .contains("nonnegative")
    );
}

#[test]
#[ignore = "measured on the hosted Apple Silicon runner"]
fn benchmark_three_layers() {
    let ids: Vec<_> = (0..200).map(|i| format!("I{i:03}")).collect();
    let mut input = example();
    input.endowments = ids
        .iter()
        .map(|id| Endowment {
            institution: id.clone(),
            amount: 1.0,
        })
        .collect();
    for layer in &mut input.layers {
        layer.liabilities = ids
            .windows(2)
            .map(|pair| Liability {
                debtor: pair[0].clone(),
                creditor: pair[1].clone(),
                amount: 1_000.0,
            })
            .collect();
    }
    let mut timings = Vec::new();
    for _ in 0..31 {
        let scenario = input.clone();
        let time = std::time::Instant::now();
        let result = std::hint::black_box(
            LayeredRun::new(scenario, Settings::default())
                .unwrap()
                .result,
        );
        timings.push(time.elapsed());
        assert!(result.converged && result.iterations > 100);
    }
    timings.sort_unstable();
    println!(
        "200 institutions, 3 layers, 597 liabilities, 31 certified scenario runs. Median {:?}, max {:?}.",
        timings[timings.len() / 2],
        timings[timings.len() - 1]
    );
}

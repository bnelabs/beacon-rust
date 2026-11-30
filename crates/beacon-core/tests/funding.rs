use beacon_core::funding::{Driver, Inputs, Outcome, Run, Settings};
use beacon_core::layered::LayeredInput;

fn direct(shock: f64, impact: f64) -> Inputs {
    let Driver::ClearingShortfall {
        network,
        mut positions,
    } = Inputs::example().unwrap().driver
    else {
        panic!("Expected a clearing example");
    };
    let mut position = positions.remove(0);
    position.price_impact = impact;
    Inputs {
        schema_version: 1,
        driver: Driver::PriceShock {
            title: network.title,
            source: network.source,
            as_of: network.as_of,
            data_kind: network.data_kind,
            unit: network.unit,
            price_change: shock,
            position: Box::new(position),
        },
    }
}

#[test]
fn clearing_shortfall_drives_only_the_holder_that_is_short() {
    let run = Run::new(Inputs::example().unwrap(), Settings::default()).unwrap();
    assert_eq!(run.clearing.as_ref().unwrap().total_shortfall, 50.0);
    let a = &run.holders[0];
    assert_eq!(a.institution, "Bank-A");
    assert_eq!(a.shortfall, Some(50.0));
    assert_eq!(a.initial_price_change, -0.05);
    assert_eq!(a.small_shock_impact_limit, Some(10.0));
    assert_eq!(a.small_shock_headroom, Some(0.999));
    let fixed = &a.fixed_margin;
    let full = &a.with_margin_feedback;
    assert_eq!(full.outcome, Outcome::Equilibrium);
    assert!(full.price < fixed.price && fixed.price < 9.95);
    assert!(full.retained_units < fixed.retained_units && fixed.retained_units < 1.0);
    assert!(full.margin > fixed.margin);
    assert!(full.position_residual <= 1e-12 && full.price_residual <= 1e-12);
    let components = a.amplification.as_ref().unwrap();
    assert!(components.loss_component > 0.0 && components.margin_component > 0.0);
    assert!(
        (components.total
            - (components.baseline + components.loss_component + components.margin_component))
            .abs()
            < 1e-12
    );
    let b = &run.holders[1];
    assert_eq!(b.shortfall, Some(0.0));
    assert_eq!(b.initial_price_change.to_bits(), 0.0_f64.to_bits());
    assert_eq!(b.with_margin_feedback.retained_units, 1.0);
    assert_eq!(b.amplification.as_ref().unwrap().total, 1.0);
    assert_eq!(run.clone().replay().unwrap(), run);
    let mut altered = run;
    altered.holders[0].initial_price_change = -0.06;
    assert!(altered.replay().is_err());
}

#[test]
fn direct_shock_with_no_price_impact_can_still_force_sales() {
    let run = Run::new(direct(-0.05, 0.0), Settings::default()).unwrap();
    assert!(run.clearing.is_none());
    let a = &run.holders[0];
    assert_eq!(a.shortfall, None);
    assert_eq!(a.with_margin_feedback.price, 9.95);
    assert!(a.with_margin_feedback.retained_units < 1.0);
    assert_eq!(a.amplification.as_ref().unwrap().total, 1.0);
}

#[test]
fn collapse_and_caps_leave_an_observation_without_amplification() {
    let run = Run::new(direct(-9.5, 0.01), Settings::default()).unwrap();
    let a = &run.holders[0];
    assert_eq!(a.with_margin_feedback.outcome, Outcome::CapitalExhausted);
    assert_eq!(a.with_margin_feedback.retained_units, 0.0);
    assert!(a.amplification.is_none());

    let run = Run::new(direct(-10.0, 0.01), Settings::default()).unwrap();
    assert_eq!(
        run.holders[0].with_margin_feedback.outcome,
        Outcome::NonPositivePrice
    );

    let run = Run::new(
        direct(-0.05, 0.01),
        Settings {
            max_iterations: 1,
            ..Settings::default()
        },
    )
    .unwrap();
    assert_eq!(
        run.holders[0].with_margin_feedback.outcome,
        Outcome::IterationLimit
    );
    assert!(run.holders[0].amplification.is_none());
}

#[test]
fn coupled_case_requires_complete_and_converged_inputs() {
    let mut incomplete = Inputs::example().unwrap();
    let Driver::ClearingShortfall { positions, .. } = &mut incomplete.driver else {
        panic!("Expected a clearing example");
    };
    positions.remove(0);
    let error = Run::new(incomplete, Settings::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("defaulting institution Bank-A"));

    let mut unknown = Inputs::example().unwrap();
    let Driver::ClearingShortfall { positions, .. } = &mut unknown.driver else {
        panic!("Expected a clearing example");
    };
    positions[1].institution = "Other-Bank".into();
    assert!(
        Run::new(unknown, Settings::default())
            .unwrap_err()
            .to_string()
            .contains("outside")
    );

    let mut settings = Settings::default();
    settings.clearing.max_iterations = 1;
    let mut unsettled = Inputs::example().unwrap();
    let Driver::ClearingShortfall { network, .. } = &mut unsettled.driver else {
        panic!("Expected a clearing example");
    };
    **network = LayeredInput::example().unwrap();
    let error = Run::new(unsettled, settings).unwrap_err().to_string();
    assert!(error.contains("converged clearing shortfalls"));
}

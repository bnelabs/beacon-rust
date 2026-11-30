use beacon_core::layered::{LayeredInput, Settings};
use beacon_core::regulatory::{Bucket, Hqla, Inputs, Run, Threshold};

fn bucket(category: &str, amount: f64) -> Bucket {
    Bucket {
        category: category.into(),
        amount,
    }
}

#[test]
fn creditor_and_price_losses_reconcile_to_worked_ratios() {
    let run = Run::new(Inputs::example().unwrap(), Settings::default()).unwrap();
    let a = &run.results[0];
    let b = &run.results[1];
    assert_eq!(a.creditor_loss, Some(100.0));
    assert_eq!(a.price_loss, Some(10.0));
    assert_eq!(a.total_applied_loss, 110.0);
    assert_eq!(b.creditor_loss, Some(0.0));
    assert_eq!(b.total_applied_loss, 0.0);
    assert_eq!(a.before.lcr.value, Some(1.5));
    assert_eq!(a.after.lcr.value, Some(0.4));
    assert_eq!(a.before.leverage.value, Some(0.1));
    assert_eq!(a.after.leverage.value, Some(0.0));
    assert_eq!(a.after.nsfr.numerator, 380.0);
    assert_eq!(a.after.nsfr.denominator, 342.0);
    assert_eq!(a.after.lcr.status, Threshold::BelowThreshold);
    assert_eq!(a.after.leverage.status, Threshold::BelowThreshold);
    assert_eq!(b.before, b.after);
    assert!(a.capital_exhausted);
    assert_eq!(run.clone().replay().unwrap(), run);
}

#[test]
fn covered_edition_applies_both_hqla_caps_and_current_flow_and_leverage_factors() {
    let mut input = Inputs::example().unwrap();
    let bank = &mut input.institutions[0];
    bank.liquidity.hqla = Hqla {
        level1: 100.0,
        level2a: 100.0,
        level2b_rmbs: 100.0,
        level2b_other: 0.0,
    };
    bank.liquidity.inflows = vec![
        bucket("operational_deposits_held", 1000.0),
        bucket("retail_loans", 500.0),
    ];
    bank.leverage.off_balance_sheet = vec![bucket("commitments", 100.0)];
    bank.leverage.securities_financing_exposure = 20.0;
    let run = Run::new(input, Settings::default()).unwrap();
    let ratios = &run.results[0].before;
    assert_eq!(ratios.liquidity.hqla_after_haircuts, 260.0);
    assert_eq!(ratios.liquidity.excluded_level2b, 50.0);
    assert!((ratios.liquidity.excluded_for_aggregate_cap - 130.0 / 3.0).abs() < 1e-12);
    assert!((ratios.lcr.numerator - 500.0 / 3.0).abs() < 1e-12);
    assert_eq!(ratios.liquidity.recognized_inflows, 75.0);
    assert_eq!(ratios.lcr.denominator, 25.0);
    assert_eq!(ratios.liquidity.inflows[0].weighted, 0.0);
    assert_eq!(ratios.leverage.denominator, 1060.0);
}

#[test]
fn zero_denominators_and_excess_loss_remain_visible() {
    let mut input = Inputs::example().unwrap();
    input.clearing.as_mut().unwrap().layers[0].liabilities[0].amount = 2_000.0;
    let bank = &mut input.institutions[0];
    bank.liquidity.outflows.clear();
    bank.leverage.derivative_exposure = 50.0;
    let run = Run::new(input, Settings::default()).unwrap();
    let bank = &run.results[0];
    assert_eq!(bank.after.lcr.status, Threshold::Unavailable);
    assert_eq!(bank.after.lcr.value, None);
    assert_eq!(bank.after.leverage.denominator, 50.0);
    assert_eq!(bank.after.nsfr.denominator, 340.0);
    assert_eq!(bank.loss_beyond_hqla, 1860.0);
    assert_eq!(bank.loss_beyond_modeled_rsf_assets, 1860.0);
}

#[test]
fn unsupported_rules_and_unsettled_creditor_loss_are_refused() {
    let mut input = Inputs::example().unwrap();
    input.institutions[0].leverage.off_balance_sheet = vec![bucket("commitments_under_1y", 200.0)];
    let error = Run::new(input, Settings::default())
        .unwrap_err()
        .to_string();
    assert!(error.contains("Unsupported leverage"));

    let mut input = Inputs::example().unwrap();
    input.institutions[0].liquidity.no_hqla_unwind_required = Some(false);
    assert!(
        Run::new(input, Settings::default())
            .unwrap_err()
            .to_string()
            .contains("unwind")
    );

    let settings = Settings {
        max_iterations: 1,
        ..Settings::default()
    };
    let mut input = Inputs::example().unwrap();
    let mut unsettled = LayeredInput::example().unwrap();
    unsettled.as_of = input.as_of;
    input.clearing = Some(unsettled);
    let error = Run::new(input, settings).unwrap_err().to_string();
    assert!(error.contains("requires converged clearing"));
}

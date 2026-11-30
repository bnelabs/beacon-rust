use beacon_core::DataKind;
use beacon_core::estimation::{EndowmentBasis, FitStatus, Inputs, MarginalPolicy, Run, Settings};

#[test]
fn both_estimates_reconcile_and_the_sample_is_replayable() {
    let run = Run::new(Inputs::example().unwrap(), Settings::default()).unwrap();
    assert_eq!(run.network_kind, DataKind::Estimated);
    assert_eq!(run.balance.matched_total, 100.0);
    for estimate in [&run.maximum_entropy, &run.sparse] {
        assert_eq!(estimate.status, FitStatus::Reconciled);
        assert!(estimate.marginal_residual.unwrap() <= run.balance.effective_tolerance);
        assert!(
            estimate
                .liabilities
                .iter()
                .all(|row| row.debtor != row.creditor && row.amount > 0.0)
        );
        for institution in &run.balance.institutions {
            let owed: f64 = estimate
                .liabilities
                .iter()
                .filter(|row| row.debtor == institution.id)
                .map(|row| row.amount)
                .sum();
            let held: f64 = estimate
                .liabilities
                .iter()
                .filter(|row| row.creditor == institution.id)
                .map(|row| row.amount)
                .sum();
            assert!(
                (owed - institution.obligation_target).abs() <= run.balance.effective_tolerance
            );
            assert!((held - institution.asset_target).abs() <= run.balance.effective_tolerance);
        }
    }
    assert!(run.sparse.liabilities.len() < run.maximum_entropy.liabilities.len());
    let bands = run.structural_bands.as_ref().unwrap();
    assert_eq!(run.draws.len(), 64);
    assert!(bands[0].total_shortfall < bands[2].total_shortfall);
    assert!(
        bands
            .windows(2)
            .all(|p| p[0].total_shortfall <= p[1].total_shortfall
                && p[0].default_count <= p[1].default_count)
    );
    assert_eq!(run.clone().replay().unwrap(), run);
    let alternative = Run::new(
        run.inputs.clone(),
        Settings {
            seed: 17,
            ..Settings::default()
        },
    )
    .unwrap();
    assert_eq!(alternative.maximum_entropy, run.maximum_entropy);
    assert_ne!(alternative.draws, run.draws);
}

#[test]
fn no_self_link_boundary_matches_the_pinned_hand_case() {
    let mut input = Inputs::example().unwrap();
    input.institutions.truncate(3);
    input.endowment_basis = EndowmentBasis::RatioOfObligations { ratio: 1.0 };
    for (index, row) in input.institutions.iter_mut().enumerate() {
        row.interbank_assets = [60.0, 30.0, 10.0][index];
        row.interbank_obligations = [40.0, 35.0, 25.0][index];
        row.endowment_loss_fraction = if index == 2 { 1.0 } else { 0.0 };
    }
    let run = Run::new(
        input,
        Settings {
            draws: 8,
            ..Settings::default()
        },
    )
    .unwrap();
    for estimate in [&run.maximum_entropy, &run.sparse] {
        assert_eq!(estimate.status, FitStatus::Reconciled);
        assert_eq!(estimate.liabilities.len(), 4);
        let result = estimate.clearing.as_ref().unwrap();
        assert!((result.total_shortfall - 15.0).abs() < 1e-9);
        assert_eq!(
            result
                .institutions
                .iter()
                .filter(|row| row.default_cause.is_some())
                .count(),
            1
        );
        assert!(result.institutions[2].default_cause.is_some());
    }
    assert!(
        run.draws
            .iter()
            .all(|row| (row.total_shortfall.unwrap() - 15.0).abs() < 1e-9)
    );
}

#[test]
fn scaling_is_explicit_and_impossible_marginals_leave_no_settlement() {
    let mut input = Inputs::example().unwrap();
    input.institutions[0].interbank_assets = 80.0;
    assert!(
        Run::new(input.clone(), Settings::default())
            .unwrap_err()
            .to_string()
            .contains("differ by")
    );
    input.marginal_policy = MarginalPolicy::ScaleToSmaller;
    let run = Run::new(input.clone(), Settings::default()).unwrap();
    assert_eq!(run.balance.unmatched_total, 65.0);
    assert_eq!(run.balance.asset_scaling_factor, 100.0 / 165.0);

    input.institutions[0].interbank_obligations = 100.0;
    let infeasible = Run::new(input, Settings::default()).unwrap();
    assert!(infeasible.balance.institutions[0].diagonal_capacity_excess > 0.0);
    assert_eq!(
        infeasible.maximum_entropy.status,
        FitStatus::InfeasibleWithoutSelfLinks
    );
    assert!(infeasible.sparse.clearing.is_none());
    assert!(infeasible.structural_bands.is_none());
}

#[test]
fn sparse_completion_avoids_stranding_a_feasible_claim() {
    let mut input = Inputs::example().unwrap();
    input.institutions.truncate(3);
    for (i, row) in input.institutions.iter_mut().enumerate() {
        row.interbank_assets = [35.0, 35.0, 30.0][i];
        row.interbank_obligations = [40.0, 40.0, 20.0][i];
    }
    let run = Run::new(input, Settings::default()).unwrap();
    assert_eq!(run.sparse.status, FitStatus::Reconciled);
    assert!(run.sparse.marginal_residual.unwrap() <= 1e-9);
    assert!(run.sparse.liabilities.len() <= 5);
}

#[test]
fn unsettled_draws_cannot_enter_the_percentiles() {
    let mut input = Inputs::example().unwrap();
    for row in &mut input.institutions {
        row.interbank_assets = 25.0;
        row.interbank_obligations = 25.0;
    }
    let settings = Settings {
        max_balance_iterations: 1,
        draws: 4,
        ..Settings::default()
    };
    let run = Run::new(input, settings).unwrap();
    assert_eq!(run.maximum_entropy.status, FitStatus::Reconciled);
    assert_eq!(run.draws.len(), 4);
    assert!(
        run.draws
            .iter()
            .any(|sample| sample.total_shortfall.is_none())
    );
    assert!(run.structural_bands.is_none());
}

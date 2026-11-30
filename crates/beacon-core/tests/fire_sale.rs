use beacon_core::fire_sale::{Asset, Holding, Inputs, Outcome, Run, Settings};

#[test]
fn worked_fire_sale_matches_pinned_hand_calculation_and_zero_impact() {
    let run = Run::new(Inputs::example().unwrap(), Settings::default()).unwrap();
    let coupled = &run.coupled;
    assert_eq!(coupled.outcome, Outcome::Converged);
    assert_eq!(
        coupled
            .rounds
            .iter()
            .map(|round| round.prices[0])
            .collect::<Vec<_>>(),
        [10.0, 7.5, 5.0]
    );
    assert_eq!(
        coupled
            .rounds
            .iter()
            .map(|round| round.shortfall[0])
            .collect::<Vec<_>>(),
        [50.0, 62.5, 62.5]
    );
    let terminal = coupled.terminal.as_ref().unwrap();
    assert_eq!(terminal.prices, [5.0]);
    assert_eq!(terminal.cash_raised, [87.5, 0.0]);
    assert_eq!(terminal.capital, [950.0, 0.0]);
    assert_eq!(terminal.clearing.total_shortfall, 62.5);
    assert_eq!(
        run.zero_impact
            .terminal
            .as_ref()
            .unwrap()
            .clearing
            .total_shortfall,
        50.0
    );
    let feedback = run.feedback.as_ref().unwrap();
    assert_eq!(feedback.added_shortfall, 12.5);
    assert_eq!(feedback.added_capital_loss, 50.0);

    let bytes = serde_json::to_vec(&run).unwrap();
    let decoded: Run = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(decoded.replay().unwrap(), run);
}

#[test]
fn price_floor_and_round_cap_do_not_publish_a_terminal_equilibrium() {
    let mut input = Inputs::example().unwrap();
    input.assets[0].price_impact = 2.0;
    let floor = Run::new(input, Settings::default()).unwrap();
    assert_eq!(
        floor.coupled.outcome,
        Outcome::PriceFloor {
            asset: "X".into(),
            round: 1
        }
    );
    assert!(floor.coupled.terminal.is_none() && floor.feedback.is_none());
    assert!(floor.zero_impact.terminal.is_some());

    let settings = Settings {
        max_rounds: 1,
        ..Settings::default()
    };
    let capped = Run::new(Inputs::example().unwrap(), settings).unwrap();
    assert_eq!(capped.coupled.outcome, Outcome::RoundLimit);
    assert!(capped.coupled.terminal.is_none());
}

#[test]
fn liquidation_order_is_explicit_and_missing_holdings_are_refused() {
    let mut input = Inputs::example().unwrap();
    input.assets[0].price_impact = 0.0;
    input.assets.push(Asset {
        id: "Y".into(),
        initial_price: 10.0,
        price_shock: 0.0,
        price_impact: 0.0,
        calibration: None,
    });
    input.books[0].holdings.push(Holding {
        asset: "Y".into(),
        units: 10.0,
    });
    input.books[1].holdings.push(Holding {
        asset: "Y".into(),
        units: 0.0,
    });
    input.network.layers[0].liabilities[0].amount = 250.0;
    let proportional = Run::new(input.clone(), Settings::default()).unwrap();
    assert_eq!(proportional.coupled.rounds[0].sold_units[0], [2.5, 2.5]);

    input.books[0].liquidation_order = Some(vec!["Y".into(), "X".into()]);
    let ordered = Run::new(input.clone(), Settings::default()).unwrap();
    assert_eq!(ordered.coupled.rounds[0].sold_units[0], [0.0, 5.0]);

    input.books[1].holdings.pop();
    assert!(Run::new(input, Settings::default()).is_err());
}

#[test]
#[ignore = "measured on the hosted Apple Silicon runner"]
fn benchmark_coupled_fire_sale() {
    use beacon_core::fire_sale::InstitutionBook;
    use beacon_core::{Endowment, Liability};

    let ids: Vec<_> = (0..200).map(|i| format!("I{i:03}")).collect();
    let mut input = Inputs::example().unwrap();
    let margin = input.books[0].margin.clone();
    input.network.endowments = ids
        .iter()
        .enumerate()
        .map(|(i, id)| Endowment {
            institution: id.clone(),
            amount: if i == 0 { 0.0 } else { 1_000.0 },
        })
        .collect();
    input.network.layers[0].liabilities = ids
        .windows(2)
        .map(|pair| Liability {
            debtor: pair[0].clone(),
            creditor: pair[1].clone(),
            amount: 300.0,
        })
        .collect();
    input.assets = (0..20)
        .map(|i| Asset {
            id: format!("X{i:02}"),
            initial_price: 10.0,
            price_shock: 0.0,
            price_impact: 0.5,
            calibration: None,
        })
        .collect();
    input.books = ids
        .iter()
        .map(|id| InstitutionBook {
            institution: id.clone(),
            initial_capital: 1_000.0,
            margin: margin.clone(),
            holdings: input
                .assets
                .iter()
                .map(|asset| Holding {
                    asset: asset.id.clone(),
                    units: 1.0,
                })
                .collect(),
            liquidation_order: None,
        })
        .collect();

    let mut times = Vec::new();
    for _ in 0..31 {
        let scenario = input.clone();
        let time = std::time::Instant::now();
        let result = std::hint::black_box(Run::new(scenario, Settings::default()).unwrap());
        times.push(time.elapsed());
        assert_eq!(result.coupled.outcome, Outcome::Converged);
        assert!(result.feedback.unwrap().added_shortfall > 0.0);
    }
    times.sort_unstable();
    println!(
        "200 institutions, 20 assets, 31 coupled-plus-baseline runs. Median {:?}, max {:?}.",
        times[times.len() / 2],
        times[times.len() - 1]
    );
}

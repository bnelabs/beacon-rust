use crate::regulatory::RuleEdition;

#[derive(Clone, Copy)]
pub(crate) enum Ledger {
    Outflows,
    Inflows,
    AvailableFunding,
    RequiredFunding,
    OffBalanceSheet,
}

impl Ledger {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Outflows => "LCR outflow",
            Self::Inflows => "LCR inflow",
            Self::AvailableFunding => "available stable funding",
            Self::RequiredFunding => "required stable funding",
            Self::OffBalanceSheet => "leverage off-balance-sheet exposure",
        }
    }

    pub(crate) fn factor(self, edition: RuleEdition, category: &str) -> Option<f64> {
        let (common, legacy, covered) = match self {
            Self::Outflows => (OUTFLOW_COMMON, OUTFLOW_LEGACY, OUTFLOW_COVERED),
            Self::Inflows => (INFLOW_COMMON, INFLOW_LEGACY, INFLOW_COVERED),
            Self::AvailableFunding => (ASF_COMMON, ASF_LEGACY, ASF_COVERED),
            Self::RequiredFunding => (RSF_COMMON, RSF_LEGACY, RSF_COVERED),
            Self::OffBalanceSheet => (CCF_COMMON, CCF_LEGACY, CCF_COVERED),
        };
        let edition_factors = match edition {
            RuleEdition::Beacon624 => legacy,
            RuleEdition::BcbsCovered2026 => covered,
        };
        common
            .iter()
            .chain(edition_factors)
            .find_map(|&(key, factor)| (key == category).then_some(factor))
    }
}

type Factors = &'static [(&'static str, f64)];

const OUTFLOW_COMMON: Factors = &[
    ("stable_retail_deposits", 0.05),
    ("less_stable_retail_deposits", 0.10),
    ("unsecured_wholesale_operational", 0.25),
    ("unsecured_wholesale_non_operational_financial", 1.0),
    ("committed_facilities_retail", 0.05),
    ("committed_facilities_financial_credit", 0.40),
];
const OUTFLOW_LEGACY: Factors = &[
    ("unsecured_wholesale_non_operational_corporate", 0.40),
    ("secured_funding_level1", 0.0),
    ("secured_funding_level2a", 0.15),
    ("secured_funding_level2b", 0.50),
    ("committed_facilities_corporate", 0.10),
    ("committed_facilities_financial_liquidity", 1.0),
    ("other_outflows", 1.0),
];
const OUTFLOW_COVERED: Factors = &[
    ("uninsured_nonoperational_corporate", 0.40),
    ("committed_credit_nonfinancial_corporate", 0.10),
    ("committed_liquidity_nonfinancial_corporate", 0.30),
    ("committed_liquidity_prudentially_supervised_banks", 0.40),
    ("committed_liquidity_other_financial_institutions", 1.0),
    ("other_contractual_outflows_at_full_runoff", 1.0),
];

const INFLOW_COMMON: Factors = &[("retail_loans", 0.50)];
const INFLOW_LEGACY: Factors = &[
    ("secured_lending_level1", 0.0),
    ("secured_lending_level2a", 0.15),
    ("secured_lending_level2b", 0.50),
    ("wholesale_operational_inflows", 0.50),
    ("wholesale_non_operational_inflows", 1.0),
    ("other_inflows", 1.0),
];
const INFLOW_COVERED: Factors = &[
    ("operational_deposits_held", 0.0),
    ("performing_nonfinancial_wholesale_inflows", 0.50),
    ("performing_financial_wholesale_inflows", 1.0),
    ("net_derivative_cash_inflows", 1.0),
];

const ASF_COMMON: Factors = &[
    ("tier1_capital", 1.0),
    ("stable_retail_deposits", 0.95),
    ("less_stable_retail_deposits", 0.90),
    ("other_liabilities", 0.0),
];
const ASF_LEGACY: Factors = &[
    ("tier2_capital", 1.0),
    ("wholesale_funding_under_1y", 0.50),
    ("wholesale_funding_over_1y", 1.0),
];
const ASF_COVERED: Factors = &[
    ("eligible_tier2_capital_at_least_1y", 1.0),
    ("eligible_funding_at_least_1y", 1.0),
    ("nonfinancial_corporate_funding_under_1y", 0.50),
    ("eligible_funding_6m_to_under_1y", 0.50),
    ("qualifying_operational_deposits", 0.50),
];

const RSF_COMMON: Factors = &[
    ("hqla_level1", 0.05),
    ("hqla_level2a", 0.15),
    ("hqla_level2b", 0.50),
    ("undrawn_committed_facilities", 0.05),
    ("other_assets", 1.0),
];
const RSF_LEGACY: Factors = &[
    ("loans_financial_under_1y", 0.15),
    ("loans_financial_over_1y", 1.0),
    ("loans_corporate_under_1y", 0.50),
    ("loans_corporate_over_1y", 0.85),
    ("loans_retail_under_1y", 0.50),
    ("loans_retail_over_1y", 0.85),
];
const RSF_COVERED: Factors = &[
    ("cash_and_central_bank_reserves", 0.0),
    ("central_bank_claims_under_6m", 0.0),
    ("financial_loans_under_6m_rehypothecatable_level1", 0.10),
    ("other_unencumbered_financial_loans_under_6m", 0.15),
    ("financial_loans_6m_to_under_1y", 0.50),
    ("financial_loans_at_least_1y", 1.0),
    ("performing_nonfinancial_loans_under_1y", 0.50),
    ("eligible_unencumbered_low_risk_loans_at_least_1y", 0.65),
    (
        "other_unencumbered_performing_nonfinancial_loans_at_least_1y",
        0.85,
    ),
    ("assets_encumbered_at_least_1y", 1.0),
];

const CCF_COMMON: Factors = &[
    ("unconditionally_cancellable_commitments", 0.10),
    ("direct_credit_substitutes", 1.0),
    ("transaction_related_contingencies", 0.50),
];
const CCF_LEGACY: Factors = &[
    ("commitments_under_1y", 0.20),
    ("commitments_over_1y", 0.50),
];
const CCF_COVERED: Factors = &[
    ("commitments", 0.40),
    ("short_term_self_liquidating_trade_letters_of_credit", 0.20),
    ("note_issuance_or_revolving_underwriting_facilities", 0.50),
];

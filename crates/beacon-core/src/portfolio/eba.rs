//! Prepare a dated, attributed subset of the EBA 2025 transparency exercise.
use super::{Case, Input, Label, MissingPolicy, Scale, Settings, Source, UnwindRequest, VERSION};
use crate::{Result, Unit, invalid, sha256};
use chrono::NaiveDate;

pub const SOURCE_URL: &str =
    "https://www.eba.europa.eu/assets/TE2025/Full_database/883401/tr_sov.csv";
pub const MAX_BYTES: u64 = 96 * 1024 * 1024;
const MEASURE: &str = "Direct exposures - On balance sheet - Total gross carrying amount of non-derivative financial assets";

const BANKS: [(&str, &str, &str); 12] = [
    ("BFXS5XCH7N0Y05NIXW11", "NL", "ABN AMRO Bank"),
    ("K8MS7FD7N5Z2WQ51AZ71", "ES", "BBVA"),
    ("R0MUWSFPU8MPRO8K5P83", "FR", "BNP Paribas"),
    ("851WYGNLUQLFZBSYGB56", "DE", "Commerzbank"),
    ("MAES062Z21O4RZ2U7M96", "DK", "Danske Bank"),
    ("7LTWFZYICNSX8D621K86", "DE", "Deutsche Bank"),
    ("549300NYKK9MWM7GGW15", "NL", "ING Groep"),
    ("2W8N8UU78PMDQKZENC08", "IT", "Intesa Sanpaolo"),
    ("529900ODI3047E2LIV03", "FI", "Nordea Bank"),
    ("5493006QMFDDMYWIAM13", "ES", "Santander"),
    ("O2RNE8IBXP4R0TD8PU41", "FR", "Société Générale"),
    ("549300TRUWO2CD2G5692", "IT", "UniCredit"),
];

const ISSUERS: [(&str, &str, &str); 12] = [
    ("1", "AT", "Austria"),
    ("2", "BE", "Belgium"),
    ("6", "DK", "Denmark"),
    ("8", "FI", "Finland"),
    ("9", "FR", "France"),
    ("10", "DE", "Germany"),
    ("15", "IT", "Italy"),
    ("21", "NL", "Netherlands"),
    ("28", "ES", "Spain"),
    ("29", "SE", "Sweden"),
    ("30", "GB", "United Kingdom"),
    ("43", "US", "United States"),
];

pub fn sample() -> Result<Case> {
    Ok(serde_json::from_slice(include_bytes!(
        "../../../../examples/eba-june-2025/portfolio-case.json"
    ))?)
}

pub fn prepare(bytes: &[u8]) -> Result<Case> {
    if bytes.len() as u64 > MAX_BYTES {
        return Err(invalid(
            "Choose the EBA sovereign exposures CSV within 96 MiB.",
        ));
    }
    let mut reader = csv::Reader::from_reader(bytes);
    let malformed = |_| invalid("The EBA sovereign exposures CSV is not in the supported format.");
    let header = reader.headers().map_err(malformed)?;
    let expected = [
        "LEI_Code",
        "NSA",
        "Period",
        "Item",
        "Label",
        "Country",
        "Accounting_portfolio",
        "Maturity",
        "Amount",
        "Row",
        "Column",
        "Sheet",
    ];
    if !header.iter().eq(expected) {
        return Err(invalid("The EBA sovereign exposure columns differ."));
    }

    let mut positions = vec![vec![None; ISSUERS.len()]; BANKS.len()];
    let mut recorded = [[false; ISSUERS.len()]; BANKS.len()];
    let mut row = csv::StringRecord::new();
    while reader.read_record(&mut row).map_err(malformed)? {
        // Maturity 8 is the published total. Adding the seven underlying bins
        // as well would count the same positions twice.
        if &row[2] != "202506" || &row[3] != "2520810" || &row[6] != "0" || &row[7] != "8" {
            continue;
        }
        let Some(bank) = BANKS.iter().position(|(lei, _, _)| *lei == &row[0]) else {
            continue;
        };
        let Some(issuer) = ISSUERS.iter().position(|(code, _, _)| *code == &row[5]) else {
            continue;
        };
        if recorded[bank][issuer]
            || &row[1] != BANKS[bank].1
            || &row[4] != MEASURE
            || &row[10] != "16"
            || &row[11] != "Sovereign"
        {
            return Err(invalid(
                "The selected EBA exposure is duplicated or differs from its official series.",
            ));
        }
        recorded[bank][issuer] = true;
        let amount = row[8].trim();
        if !matches!(amount, "" | ":" | "NA" | "N/A") {
            let value: f64 = amount
                .parse()
                .map_err(|_| invalid("A selected EBA amount is invalid."))?;
            if !value.is_finite() || value < 0.0 {
                return Err(invalid(
                    "An EBA gross carrying amount must be finite and nonnegative.",
                ));
            }
            positions[bank][issuer] = Some(value);
        }
    }
    if !positions.iter().flatten().any(Option::is_some) {
        return Err(invalid(
            "The CSV contains none of the selected June 2025 disclosures.",
        ));
    }
    let labels = |id: &str, name: &str| Label {
        id: id.into(),
        name: name.into(),
    };
    Ok(Case {
        input: Input {
            schema_version: VERSION,
            observed_on: NaiveDate::from_ymd_opt(2025, 6, 30).expect("known reporting date"),
            currency: Unit::Eur,
            scale: Scale::Millions,
            source: Source {
                name: "European Banking Authority · 2025 EU-wide Transparency Exercise".into(),
                scope: "Gross carrying amounts of direct, on-balance-sheet, non-derivative assets. All maturities and accounting portfolios. Selected banking groups and issuer countries. Positions are grouped by issuer country.".into(),
                url: Some(SOURCE_URL.into()),
                published_on: NaiveDate::from_ymd_opt(2025, 12, 4),
                body_sha256: Some(sha256(bytes)),
            },
            institutions: BANKS.iter().map(|(id, _, name)| labels(id, name)).collect(),
            instruments: ISSUERS.iter().map(|(_, id, name)| labels(id, name)).collect(),
            positions,
        },
        settings: Settings {
            missing_policy: MissingPolicy::ExcludeInstitutions,
            unwind: Some(UnwindRequest { instrument: "FR".into(), minimum_share: 0.25 }),
        },
    })
}

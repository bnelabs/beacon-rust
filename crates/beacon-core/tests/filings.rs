use beacon_core::filings::{Cik, History, Origin};
use beacon_core::parse_cutoff;
use serde::Deserialize;

const JPM: &[u8] = include_bytes!("../../../fixtures/filings/jpm-filings-excerpt.json");
const MAIN: &str = r#"{
    "cik":"0000012345",
    "entityType":"operating",
    "name":"Example Banking Group",
    "filings":{
        "recent":{
            "accessionNumber":["0000000123-25-000042","0000000123-25-000043"],
            "form":["10-Q","4"],
            "filingDate":["2025-08-04","2025-08-05"],
            "reportDate":["2025-06-30",""],
            "acceptanceDateTime":["2025-08-03T17:46:00-04:00",null]
        },
        "files":[
            {"name":"CIK0000012345-submissions-001.json",
             "filingFrom":"2024-08-02","filingTo":"2024-08-09","filingCount":2}
        ]
    }
}"#;
const BLOCK: &str = r#"{
    "accessionNumber":["0000000123-24-000042","0000000123-24-000043"],
    "form":["10-Q","10-Q/A"],
    "filingDate":["2024-08-02","2024-08-09"],
    "reportDate":["2024-06-30","2024-06-30"],
    "acceptanceDateTime":["2024-08-02T20:32:00Z","2024-08-09T16:45:00Z"]
}"#;
const BLOCK_NAME: &str = "CIK0000012345-submissions-001.json";

#[test]
fn json_workspaces_reopen_through_a_tagged_request() {
    #[derive(Deserialize)]
    #[serde(tag = "action", rename_all = "snake_case")]
    enum Command {
        Filings { history: History },
    }

    let now = parse_cutoff("2026-11-30T10:00:00Z").unwrap();
    let mut history = History::default();
    history
        .import_recent(JPM, None, Origin::ImportedFile, now)
        .unwrap();
    let bytes = serde_json::to_vec(&serde_json::json!({
        "action": "filings", "history": history
    }))
    .unwrap();
    let Command::Filings { history } = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(history.as_of(None, now).filings.len(), 3);
}

#[test]
fn official_index_excerpt_keeps_the_parent_and_periods_separate() {
    let cik: Cik = "0000019617".parse().unwrap();
    let first = parse_cutoff("2026-11-30T10:00:00Z").unwrap();
    let mut history = History::default();
    let imported = history
        .import_recent(JPM, Some(cik), Origin::ImportedFile, first)
        .unwrap();
    assert_eq!(imported.company, cik);
    assert_eq!(imported.added_or_revised, 3);
    assert!(
        history
            .as_of(Some(cik), parse_cutoff("2026-11-29").unwrap())
            .filings
            .is_empty()
    );
    let current = history.as_of(Some(cik), first);
    assert_eq!(current.companies[0].name, "JPMORGAN CHASE & CO");
    assert_eq!(current.filings[0].filing.form, "10-Q");
    assert_eq!(current.filings[0].filing.filed_on.to_string(), "2026-11-03");
    assert_eq!(
        current.filings[0].filing.period_end.unwrap().to_string(),
        "2026-09-30"
    );
    assert_eq!(current.filings[0].filing.accepted_at, None);
    assert!(
        current.filings[0]
            .index_url
            .ends_with("/19617/000162828026069523/0001628280-26-069523-index.htm")
    );
}

#[test]
fn archive_receipts_gate_visibility_and_keep_the_original_and_amendment() {
    let mut history = History::default();
    let cik = "12345".parse().unwrap();
    let first = parse_cutoff("2025-08-07T10:00:00Z").unwrap();
    let later = parse_cutoff("2025-08-08T10:00:00Z").unwrap();
    let initial = history
        .import_recent(MAIN.as_bytes(), None, Origin::ImportedFile, first)
        .unwrap();
    assert_eq!(initial.added_or_revised, 1);
    assert_eq!(initial.source_rows, 2);
    let repeated = history
        .import_recent(MAIN.as_bytes(), Some(cik), Origin::ImportedFile, later)
        .unwrap();
    assert_eq!(repeated.added_or_revised, 0);
    assert_eq!(initial.receipt, repeated.receipt);
    let at_first = history.as_of(Some(cik), first);
    assert!(!at_first.older_files[0].saved);
    assert_eq!(
        at_first.filings[0].filing.accepted_at,
        Some(parse_cutoff("2025-08-03T21:46:00Z").unwrap())
    );
    assert_eq!(
        history.older_file_url(cik, BLOCK_NAME).unwrap(),
        format!("https://data.sec.gov/submissions/{BLOCK_NAME}")
    );
    let imported = history
        .import_older(
            cik,
            BLOCK_NAME,
            BLOCK.as_bytes(),
            Origin::ImportedFile,
            later,
        )
        .unwrap();
    assert_eq!(imported.added_or_revised, 2);
    assert_eq!(history.as_of(Some(cik), first).filings.len(), 1);
    let accepted = history.as_of(Some(cik), later);
    assert!(accepted.older_files[0].saved);
    assert_eq!(accepted.filings.len(), 3);
    assert_eq!(accepted.filings[1].filing.form, "10-Q/A");
    assert_ne!(
        accepted.filings[1].filing.accession,
        accepted.filings[2].filing.accession
    );
}

#[test]
fn rejects_mismatched_company_damaged_columns_and_wrong_archive_without_changing_the_history() {
    let mut history = History::default();
    let cik = "12345".parse().unwrap();
    let first = parse_cutoff("2025-08-07").unwrap();
    let later = parse_cutoff("2025-08-08").unwrap();
    assert!(
        history
            .import_recent(
                MAIN.as_bytes(),
                Some("1".parse().unwrap()),
                Origin::ImportedFile,
                first
            )
            .is_err()
    );
    assert!(
        history
            .import_recent(
                MAIN.replace(r#"["10-Q","4"]"#, r#"["10-Q"]"#).as_bytes(),
                None,
                Origin::ImportedFile,
                first
            )
            .is_err()
    );
    assert!(
        history
            .import_recent(
                MAIN.replace(BLOCK_NAME, "../../sample.json").as_bytes(),
                None,
                Origin::ImportedFile,
                first
            )
            .is_err()
    );
    assert!(history.is_empty());
    history
        .import_recent(MAIN.as_bytes(), Some(cik), Origin::ImportedFile, first)
        .unwrap();
    assert!(
        history
            .import_older(
                cik,
                BLOCK_NAME,
                BLOCK.replace("2024-08-09", "2024-08-12").as_bytes(),
                Origin::ImportedFile,
                later
            )
            .is_err()
    );
    assert!(
        history
            .import_older(
                cik,
                "CIK0000012345-submissions-002.json",
                BLOCK.as_bytes(),
                Origin::ImportedFile,
                later
            )
            .is_err()
    );
    assert_eq!(history.as_of(Some(cik), later).filings.len(), 1);
}

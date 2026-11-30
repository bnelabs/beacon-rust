use beacon_core::legacy::Export;
use beacon_core::{Error, parse_cutoff};

const MANIFEST: &[u8] = include_bytes!("../../../fixtures/legacy-snapshot/export.json");
const FRAME: &[u8] = include_bytes!("../../../fixtures/legacy-snapshot/panel.csv");

fn import(manifest: &[u8], frame: &[u8]) -> Result<beacon_core::legacy::ImportedSnapshot, Error> {
    let export: Export = serde_json::from_slice(manifest)?;
    export.import(parse_cutoff("2026-11-30").unwrap(), |name| {
        assert_eq!(name, "panel.csv");
        Ok(frame.to_vec())
    })
}

#[test]
fn legacy_identity_panel_grain_and_nulls_survive_import() {
    let archive = import(MANIFEST, FRAME).unwrap();
    archive.verify().unwrap();
    assert_eq!(
        archive.snapshot.snapshot_id,
        "sha256:f20a8a9fdc8ab1eed22943f89bbea06cc75a4ca4078def96d8c6822195a0e995"
    );
    let prior = archive.as_of(parse_cutoff("2025-01-04T11:59:59Z").unwrap());
    assert!(!prior.available && prior.tables.is_none());
    let capture = archive.as_of(parse_cutoff("2025-01-04T12:00:00Z").unwrap());
    assert!(capture.available && capture.imported_at > capture.captured_at);
    let tables = capture.tables.unwrap();
    let rows = tables[0].rows.as_ref().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].period, rows[1].period);
    assert_eq!(rows[0].entities, ["A"]);
    assert_eq!(rows[1].entities, ["B"]);
    assert_eq!(rows[1].value, None);
    let serialized = serde_json::to_string(&archive).unwrap();
    assert!(!serialized.contains("legacy-synthetic"));
}

#[test]
fn tampering_ambiguous_keys_and_external_paths_are_rejected() {
    assert!(
        import(MANIFEST, b"changed")
            .unwrap_err()
            .to_string()
            .contains("SHA-256")
    );
    let mut input: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
    input["files"][0]["csv"]["mapping"]["entity_columns"] = serde_json::json!([]);
    let problem = import(&serde_json::to_vec(&input).unwrap(), FRAME)
        .unwrap_err()
        .to_string();
    assert!(problem.contains("Ambiguous time and entity"));
    input["files"][0]["filename"] = serde_json::json!("../panel.csv");
    let problem = import(&serde_json::to_vec(&input).unwrap(), FRAME)
        .unwrap_err()
        .to_string();
    assert!(problem.contains("inside the export folder"));
}

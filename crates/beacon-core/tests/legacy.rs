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

#[test]
fn snappy_parquet_preserves_timestamp_precision_and_optional_values() {
    use std::sync::Arc;

    use parquet::basic::Compression;
    use parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int64Type};
    use parquet::file::metadata::KeyValue;
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;
    use sha2::{Digest, Sha256};

    let dates = [
        "2025-01-02T00:00:00Z",
        "2025-01-02T00:00:00.000000031Z",
        "2025-01-03T00:00:00Z",
    ]
    .map(|date| parse_cutoff(date).unwrap().timestamp_nanos_opt().unwrap());
    let mut payload = Vec::new();
    {
        let schema = Arc::new(
            parse_message_type(
                "message Panel {
                REQUIRED INT64 Date (TIMESTAMP(NANOS,true));
                REQUIRED BINARY Entity (UTF8);
                OPTIONAL DOUBLE Value;
                REQUIRED INT64 __index_level_0__;
            }",
            )
            .unwrap(),
        );
        let properties = Arc::new(
            WriterProperties::builder()
                .set_compression(Compression::SNAPPY)
                .set_key_value_metadata(Some(vec![KeyValue {
                    key: "pandas".into(),
                    value: Some(r#"{"index_columns":["__index_level_0__"]}"#.into()),
                }]))
                .build(),
        );
        let mut writer = SerializedFileWriter::new(&mut payload, schema, properties).unwrap();
        let mut group = writer.next_row_group().unwrap();
        let mut period = group.next_column().unwrap().unwrap();
        period
            .typed::<Int64Type>()
            .write_batch(&dates, None, None)
            .unwrap();
        period.close().unwrap();
        let mut entity = group.next_column().unwrap().unwrap();
        let keys = ["A", "B", "A"].map(|name| ByteArray::from(name.as_bytes().to_vec()));
        entity
            .typed::<ByteArrayType>()
            .write_batch(&keys, None, None)
            .unwrap();
        entity.close().unwrap();
        let mut values = group.next_column().unwrap().unwrap();
        values
            .typed::<DoubleType>()
            .write_batch(&[2.50, 2.75], Some(&[1, 0, 1]), None)
            .unwrap();
        values.close().unwrap();
        let mut index = group.next_column().unwrap().unwrap();
        index
            .typed::<Int64Type>()
            .write_batch(&[4, 7, 12], None, None)
            .unwrap();
        index.close().unwrap();
        group.close().unwrap();
        writer.close().unwrap();
    }
    let mut manifest: serde_json::Value = serde_json::from_slice(MANIFEST).unwrap();
    let file = manifest["files"][0].as_object_mut().unwrap();
    let csv = file.remove("csv").unwrap();
    file.insert("filename".to_owned(), serde_json::json!("panel.parquet"));
    file.insert(
        "parquet".to_owned(),
        serde_json::json!({"index_columns": ["__index_level_0__"], "mapping": csv["mapping"]}),
    );
    let sha: String = Sha256::digest(&payload)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    file.insert("sha256".to_owned(), serde_json::json!(sha));
    if let Some(directory) = std::env::var_os("BEACON_LEGACY_PARQUET_TEST_DIR") {
        let directory = std::path::PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("panel.parquet"), &payload).unwrap();
        std::fs::write(
            directory.join("export.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }
    let export: Export = serde_json::from_value(manifest).unwrap();
    let imported = export
        .import(parse_cutoff("2026-11-30").unwrap(), |name| {
            assert_eq!(name, "panel.parquet");
            Ok(payload.clone())
        })
        .unwrap();
    imported.verify().unwrap();
    let rows = &imported.tables[0].series.as_ref().unwrap().rows;
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[1].period.timestamp_nanos_opt(), Some(dates[1]));
    assert_eq!(rows[1].entities, ["B"]);
    assert_eq!(rows[1].value, None);
}

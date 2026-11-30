use beacon_core::legacy::exposure::{Export, ImportedExposure};
use beacon_core::{Error, Unit, parse_cutoff};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const MANIFEST: &[u8] = include_bytes!("../../../fixtures/legacy-exposure/export.json");
const MATRIX: &[u8] = include_bytes!("../../../fixtures/legacy-exposure/matrix.csv");

fn import(manifest: Value, matrix: Vec<u8>) -> Result<ImportedExposure, Error> {
    let export: Export = serde_json::from_value(manifest)?;
    export.import(parse_cutoff("2026-11-30").unwrap(), |_| Ok(matrix))
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[test]
fn archived_exposures_keep_directed_edges_and_separate_digest_evidence() {
    let manifest: Value = serde_json::from_slice(MANIFEST).unwrap();
    let archive = import(manifest.clone(), MATRIX.to_vec()).unwrap();
    archive.verify().unwrap();
    assert_eq!(archive.unit, Some(Unit::Usd));
    assert_eq!(archive.manifest.n_rows, 4);
    assert_eq!(archive.manifest.n_edges, 3);
    assert_eq!(archive.liabilities[0].debtor, "A");
    assert_eq!(archive.liabilities[0].creditor, "B");
    assert_eq!(archive.liabilities[0].amount, 15.0);
    assert_eq!(archive.manifest.duplicate_pairs, [["A", "B"]]);
    assert!(archive.manifest.economic_at() < archive.manifest.uploaded_at);
    assert!(archive.manifest.uploaded_at < archive.imported_at);
    assert_ne!(
        archive.manifest.content_hash,
        format!("sha256:{}", archive.matrix_sha256)
    );

    let mut invalid = manifest.clone();
    invalid["orientation"] = json!("creditor_to_debtor");
    assert!(import(invalid, MATRIX.to_vec()).is_err());
    assert!(import(manifest.clone(), b"modified".to_vec()).is_err());
    let mut invalid = manifest;
    invalid["manifest"]["gross_notional"] = json!(37);
    assert!(import(invalid, MATRIX.to_vec()).is_err());
}

#[test]
fn original_snappy_matrix_retains_exact_reporting_time() {
    use std::sync::Arc;

    use parquet::basic::Compression;
    use parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int64Type};
    use parquet::file::properties::WriterProperties;
    use parquet::file::writer::SerializedFileWriter;
    use parquet::schema::parser::parse_message_type;

    let stamp = parse_cutoff("2025-01-02T00:00:00Z")
        .unwrap()
        .timestamp_nanos_opt()
        .unwrap();
    let mut payload = Vec::new();
    {
        let schema = Arc::new(
            parse_message_type(
                "message Exposures {
                    REQUIRED BINARY debtor (UTF8);
                    REQUIRED BINARY creditor (UTF8);
                    REQUIRED DOUBLE amount;
                    REQUIRED INT64 as_of (TIMESTAMP(NANOS,true));
                }",
            )
            .unwrap(),
        );
        let properties = Arc::new(
            WriterProperties::builder()
                .set_compression(Compression::SNAPPY)
                .build(),
        );
        let mut writer = SerializedFileWriter::new(&mut payload, schema, properties).unwrap();
        let mut group = writer.next_row_group().unwrap();
        for keys in [["A", "A", "C"], ["B", "C", "A"]] {
            let mut column = group.next_column().unwrap().unwrap();
            let keys = keys.map(|name| ByteArray::from(name.as_bytes().to_vec()));
            column
                .typed::<ByteArrayType>()
                .write_batch(&keys, None, None)
                .unwrap();
            column.close().unwrap();
        }
        let mut amount = group.next_column().unwrap().unwrap();
        amount
            .typed::<DoubleType>()
            .write_batch(&[21.0, 5.0, 7.0], None, None)
            .unwrap();
        amount.close().unwrap();
        let mut date = group.next_column().unwrap().unwrap();
        date.typed::<Int64Type>()
            .write_batch(&[stamp; 3], None, None)
            .unwrap();
        date.close().unwrap();
        group.close().unwrap();
        writer.close().unwrap();
    }
    let raw_matrix = b"debtor,creditor,amount,as_of\nA,B,12,2025-01-02T00:00:00Z\nA,B,9,2025-01-02T00:00:00Z\nA,C,5,2025-01-02T00:00:00Z\nC,A,7,2025-01-02T00:00:00Z\n";
    let mut manifest: Value = serde_json::from_slice(MANIFEST).unwrap();
    manifest["manifest"]["uploaded_at"] = json!("2025-01-06T12:00:00.000000031Z");
    manifest["manifest"]["byte_size"] = json!(raw_matrix.len());
    manifest["manifest"]["content_hash"] = json!(format!("sha256:{}", sha256(raw_matrix)));
    manifest["manifest"]["gross_notional"] = json!(33);
    manifest["matrix"] = json!({
        "filename": "matrix.parquet",
        "sha256": sha256(&payload),
        "format": "parquet"
    });
    if let Some(directory) = std::env::var_os("BEACON_LEGACY_PARQUET_TEST_DIR") {
        let directory = std::path::PathBuf::from(directory).join("exposure");
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(directory.join("matrix.parquet"), &payload).unwrap();
        std::fs::write(
            directory.join("export.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
    }
    let second = import(manifest, payload).unwrap();
    second.verify().unwrap();
    assert_eq!(second.liabilities[0].amount, 21.0);
    assert_eq!(
        second.manifest.economic_at().timestamp_nanos_opt(),
        Some(stamp)
    );
    assert_eq!(second.manifest.uploaded_at.timestamp_subsec_nanos(), 31);
}

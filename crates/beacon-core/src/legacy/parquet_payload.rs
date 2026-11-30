use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bytes::Bytes;
use chrono::{DateTime, Utc};
use parquet::basic::{ConvertedType, LogicalType, TimeUnit, Type as PhysicalType};
use parquet::file::reader::{FileReader, SerializedFileReader};
use parquet::record::Field;
use parquet::schema::types::Type;
use serde::Deserialize;

use super::{
    Fingerprint, ParquetSpec, Parsed, Row, column_positions, mapping_review, projected_series,
    timestamp,
};
use crate::{Result, invalid};

#[derive(Deserialize)]
struct PandasMetadata {
    index_columns: Vec<PandasIndex>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum PandasIndex {
    Column(String),
    Inline { kind: String },
}

pub(super) fn pandas_index_columns(payload: Vec<u8>) -> Result<Vec<String>> {
    let file = SerializedFileReader::new(Bytes::from(payload)).map_err(parquet_error)?;
    let metadata = file.metadata().file_metadata();
    let mut entries = metadata
        .key_value_metadata()
        .into_iter()
        .flatten()
        .filter(|entry| entry.key == "pandas");
    let Some(entry) = entries.next() else {
        return Ok(Vec::new());
    };
    let raw = entry
        .value
        .as_deref()
        .filter(|_| entries.next().is_none())
        .ok_or_else(|| invalid("The Parquet file has ambiguous pandas index metadata."))?;
    let pandas: PandasMetadata = serde_json::from_str(raw)
        .map_err(|_| invalid("The Parquet file has unreadable pandas index metadata."))?;
    let mut columns = Vec::new();
    for index in pandas.index_columns {
        match index {
            PandasIndex::Column(name) => columns.push(name),
            PandasIndex::Inline { kind } if kind == "range" => {}
            PandasIndex::Inline { .. } => {
                return Err(invalid(
                    "The Parquet file has an unsupported pandas index type.",
                ));
            }
        }
    }
    Ok(columns)
}

pub(super) fn parse(
    fingerprint: &Fingerprint,
    spec: ParquetSpec,
    payload: Vec<u8>,
) -> Result<Parsed> {
    let file = SerializedFileReader::new(Bytes::from(payload)).map_err(parquet_error)?;
    let metadata = file.metadata().file_metadata();
    if usize::try_from(metadata.num_rows()).ok() != Some(fingerprint.rows) {
        return Err(invalid(
            "Parquet row count disagrees with the legacy fingerprint.",
        ));
    }
    let schema = metadata.schema_descr().root_schema();
    let fields = schema.get_fields();
    let excluded: BTreeSet<_> = spec.index_columns.iter().map(String::as_str).collect();
    if excluded.len() != spec.index_columns.len()
        || excluded
            .iter()
            .any(|name| !fields.iter().any(|field| field.name() == *name))
        || !fields
            .iter()
            .filter(|field| !excluded.contains(field.name()))
            .map(|field| field.name())
            .eq(fingerprint.column_names.iter().map(String::as_str))
    {
        return Err(invalid(
            "Parquet column names or index fields disagree with the legacy fingerprint.",
        ));
    }
    let Some(mapping) = spec.mapping else {
        return Ok((Some(fingerprint.rows), None, Some("Parquet shape is verified. Supply an explicit series mapping to query observations.".to_owned())));
    };
    if let Some(review) = mapping_review(&fingerprint.code, &mapping) {
        return Ok((Some(fingerprint.rows), None, Some(review.to_owned())));
    }
    let names: csv::StringRecord = fields.iter().map(|field| field.name()).collect();
    let (period, value, entities) = column_positions(&names, &mapping)?;
    let period_type = &fields[period];
    let period_is_nanos = nanos_timestamp(period_type);
    if !period_field(period_type, period_is_nanos)
        || !number_field(&fields[value])
        || entities
            .iter()
            .any(|index| !text_field(&fields[*index]) && !integer_field(&fields[*index]))
    {
        return Err(invalid(
            "The Parquet mapping needs a date or timestamp, a primitive numeric value, and text or integer entity fields.",
        ));
    }
    let projection = Type::group_type_builder(schema.name())
        .with_fields(
            std::iter::once(period)
                .chain(std::iter::once(value))
                .chain(entities.iter().copied())
                .map(|index| Arc::clone(&fields[index]))
                .collect(),
        )
        .build()
        .map_err(parquet_error)?;
    let mut rows = Vec::new();
    for row in file.get_row_iter(Some(projection)).map_err(parquet_error)? {
        let row = row.map_err(parquet_error)?;
        let columns: BTreeMap<_, _> = row
            .get_column_iter()
            .map(|(name, value)| (name.as_str(), value))
            .collect();
        let period = columns
            .get(mapping.period_column.as_str())
            .and_then(|field| read_period(field, period_is_nanos))
            .ok_or_else(|| invalid("A Parquet observation has an invalid reporting time."))?;
        let value = columns
            .get(mapping.value_column.as_str())
            .and_then(|field| read_value(field))
            .ok_or_else(|| invalid("A Parquet observation has an invalid value."))?;
        let entities = mapping
            .entity_columns
            .iter()
            .map(|name| {
                columns
                    .get(name.as_str())
                    .and_then(|field| entity(field))
                    .ok_or_else(|| invalid("A Parquet observation has an invalid entity key."))
            })
            .collect::<Result<_>>()?;
        rows.push(Row {
            period,
            entities,
            value,
        });
    }
    if rows.len() != fingerprint.rows {
        return Err(invalid(
            "Decoded Parquet rows disagree with the legacy fingerprint.",
        ));
    }
    Ok((
        Some(rows.len()),
        Some(projected_series(fingerprint, mapping, rows)?),
        None,
    ))
}

pub(super) fn nanos_timestamp(field: &Type) -> bool {
    matches!(
        field.get_basic_info().logical_type_ref(),
        Some(LogicalType::Timestamp(timestamp)) if timestamp.unit == TimeUnit::NANOS
    )
}

pub(super) fn period_field(field: &Type, nanos: bool) -> bool {
    if !field.is_primitive() {
        return false;
    }
    let physical = field.get_physical_type();
    let converted = field.get_basic_info().converted_type();
    text_field(field)
        || (physical == PhysicalType::INT32 && converted == ConvertedType::DATE)
        || (physical == PhysicalType::INT64
            && (matches!(
                converted,
                ConvertedType::TIMESTAMP_MILLIS | ConvertedType::TIMESTAMP_MICROS
            ) || nanos && converted == ConvertedType::NONE))
}

pub(super) fn text_field(field: &Type) -> bool {
    field.is_primitive()
        && field.get_physical_type() == PhysicalType::BYTE_ARRAY
        && field.get_basic_info().converted_type() == ConvertedType::UTF8
}

fn integer_field(field: &Type) -> bool {
    use ConvertedType::{INT_8, INT_16, INT_32, INT_64, NONE, UINT_8, UINT_16, UINT_32, UINT_64};
    field.is_primitive()
        && matches!(
            (
                field.get_physical_type(),
                field.get_basic_info().converted_type()
            ),
            (
                PhysicalType::INT32,
                NONE | INT_8 | INT_16 | INT_32 | UINT_8 | UINT_16 | UINT_32
            ) | (PhysicalType::INT64, NONE | INT_64 | UINT_64)
        )
}

pub(super) fn number_field(field: &Type) -> bool {
    integer_field(field)
        || (field.is_primitive()
            && matches!(
                field.get_physical_type(),
                PhysicalType::FLOAT | PhysicalType::DOUBLE
            ))
}

pub(super) fn read_period(field: &Field, nanos: bool) -> Option<DateTime<Utc>> {
    match field {
        Field::Str(value) => timestamp(value),
        Field::Date(days) => DateTime::from_timestamp(i64::from(*days) * 86_400, 0),
        Field::TimestampMillis(value) => DateTime::from_timestamp_millis(*value),
        Field::TimestampMicros(value) => DateTime::from_timestamp_micros(*value),
        Field::Long(value) if nanos => Some(DateTime::from_timestamp_nanos(*value)),
        _ => None,
    }
}

pub(super) fn read_value(field: &Field) -> Option<Option<f64>> {
    if matches!(field, Field::Null) {
        return Some(None);
    }
    let value = match field {
        Field::Byte(value) => f64::from(*value),
        Field::Short(value) => f64::from(*value),
        Field::Int(value) => f64::from(*value),
        Field::Long(value) => *value as f64,
        Field::UByte(value) => f64::from(*value),
        Field::UShort(value) => f64::from(*value),
        Field::UInt(value) => f64::from(*value),
        Field::ULong(value) => *value as f64,
        Field::Float(value) => f64::from(*value),
        Field::Double(value) => *value,
        _ => return None,
    };
    value.is_finite().then_some(Some(value))
}

fn entity(field: &Field) -> Option<String> {
    match field {
        Field::Str(value) => Some(value.clone()),
        Field::Byte(value) => Some(value.to_string()),
        Field::Short(value) => Some(value.to_string()),
        Field::Int(value) => Some(value.to_string()),
        Field::Long(value) => Some(value.to_string()),
        Field::UByte(value) => Some(value.to_string()),
        Field::UShort(value) => Some(value.to_string()),
        Field::UInt(value) => Some(value.to_string()),
        Field::ULong(value) => Some(value.to_string()),
        _ => None,
    }
}

pub(super) fn parquet_error(error: parquet::errors::ParquetError) -> crate::Error {
    invalid(format!("Read the legacy Parquet payload: {error}"))
}

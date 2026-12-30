//! Deterministic canonical JSON and JSONL encoders enforcing integer-only wire rules.

use std::collections::BTreeMap;
use std::fmt;

use serde::Serialize;
use serde_json::{Map, Value};

/// Deterministic map alias (`BTreeMap`) for wire payloads.
pub type CanonicalMap<V> = BTreeMap<String, V>;

/// Errors returned when encoding a Collet wire payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SchemaError {
    /// Wire payloads must never contain IEEE-754 floating-point numbers (`f32`/`f64`).
    FloatForbidden,
    /// Underlying JSON serialization failure.
    Serialize(String),
}

impl fmt::Display for SchemaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FloatForbidden => {
                f.write_str("IEEE-754 floating-point numbers are forbidden in Collet wire schemas")
            }
            Self::Serialize(msg) => write!(f, "JSON serialization error: {msg}"),
        }
    }
}

impl std::error::Error for SchemaError {}

fn canonicalize_value(value: Value) -> Result<Value, SchemaError> {
    match value {
        Value::Null | Value::Bool(_) | Value::String(_) => Ok(value),
        Value::Number(num) => {
            if num.is_i64() || num.is_u64() {
                Ok(Value::Number(num))
            } else {
                Err(SchemaError::FloatForbidden)
            }
        }
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                out.push(canonicalize_value(item)?);
            }
            Ok(Value::Array(out))
        }
        Value::Object(map) => canonicalize_object(map),
    }
}

fn canonicalize_object(map: Map<String, Value>) -> Result<Value, SchemaError> {
    let mut sorted = BTreeMap::new();
    for (k, v) in map {
        sorted.insert(k, canonicalize_value(v)?);
    }
    let mut out = Map::new();
    for (k, v) in sorted {
        out.insert(k, v);
    }
    Ok(Value::Object(out))
}

fn to_canonical_value<T: Serialize>(value: &T) -> Result<Value, SchemaError> {
    let raw = serde_json::to_value(value).map_err(|e| SchemaError::Serialize(e.to_string()))?;
    canonicalize_value(raw)
}

/// Serialize `value` to compact, deterministic UTF-8 JSON with sorted object keys
/// and integer-only validation.
pub fn to_canonical_json<T: Serialize>(value: &T) -> Result<String, SchemaError> {
    let canonical = to_canonical_value(value)?;
    serde_json::to_string(&canonical).map_err(|e| SchemaError::Serialize(e.to_string()))
}

/// Serialize `value` to pretty-printed, deterministic UTF-8 JSON with sorted object keys
/// and integer-only validation.
pub fn to_canonical_json_pretty<T: Serialize>(value: &T) -> Result<String, SchemaError> {
    let canonical = to_canonical_value(value)?;
    serde_json::to_string_pretty(&canonical).map_err(|e| SchemaError::Serialize(e.to_string()))
}

/// Serialize a single record to a single-line JSONL record terminated with `\n`.
pub fn to_jsonl_line<T: Serialize>(value: &T) -> Result<String, SchemaError> {
    let mut line = to_canonical_json(value)?;
    line.push('\n');
    Ok(line)
}

/// Serialize a slice of records to canonical newline-delimited JSONL.
pub fn write_jsonl<T: Serialize>(items: &[T]) -> Result<String, SchemaError> {
    let mut out = String::new();
    for item in items {
        let line = to_canonical_json(item)?;
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use proptest::prelude::*;
    use serde::Deserialize;

    use super::*;
    use crate::envelope::{ErrorEnvelope, JsonEnvelope, ToolName};
    use crate::units::{BasisPoints, ByteCount, Micros, Millis, SchemaVersion};

    #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    struct SamplePayload {
        cpu_bps: BasisPoints,
        latency_us: Micros,
        rss_bytes: ByteCount,
        tags: CanonicalMap<u64>,
    }

    #[test]
    fn rejects_ieee_floats_on_wire() {
        #[derive(Serialize)]
        struct BadPayload {
            ratio: f64,
        }
        let err = to_canonical_json(&BadPayload { ratio: 0.5 }).unwrap_err();
        assert_eq!(err, SchemaError::FloatForbidden);
    }

    #[test]
    fn canonicalizes_key_order_identically_regardless_of_map_type() {
        let mut a = HashMap::new();
        a.insert("z".to_string(), 1u64);
        a.insert("a".to_string(), 2u64);
        a.insert("m".to_string(), 3u64);

        let mut b = BTreeMap::new();
        b.insert("m".to_string(), 3u64);
        b.insert("z".to_string(), 1u64);
        b.insert("a".to_string(), 2u64);

        let ja = to_canonical_json(&a).unwrap();
        let jb = to_canonical_json(&b).unwrap();
        assert_eq!(ja, jb);
        assert_eq!(ja, r#"{"a":2,"m":3,"z":1}"#);
    }

    #[test]
    fn envelopes_round_trip_and_refinements_reject_out_of_range() {
        let mut tags = CanonicalMap::new();
        tags.insert("grove".into(), 42);
        let env = JsonEnvelope::v1(
            ToolName::Gauge,
            "gauge.summary.v1",
            Millis::new(1_735_560_000_000),
            SamplePayload {
                cpu_bps: BasisPoints::from_ratio(1, 4),
                latency_us: Micros::new(250),
                rss_bytes: ByteCount::new(4096),
                tags,
            },
        );
        let wire = to_canonical_json(&env).unwrap();
        let decoded: JsonEnvelope<SamplePayload> = serde_json::from_str(&wire).unwrap();
        assert_eq!(decoded, env);
        assert_eq!(decoded.data.cpu_bps.as_u32(), 2500);

        let err_env = ErrorEnvelope::v1(ToolName::Seam, "E_IO", "missing diff");
        let err_wire = to_canonical_json(&err_env).unwrap();
        let decoded_err: ErrorEnvelope = serde_json::from_str(&err_wire).unwrap();
        assert_eq!(decoded_err, err_env);

        assert!(serde_json::from_str::<BasisPoints>("10001").is_err());
        assert!(serde_json::from_str::<SchemaVersion>("0").is_err());
    }

    proptest! {
        #[test]
        fn proptest_canonical_json_and_jsonl_are_deterministic_and_single_line(
            entries in prop::collection::btree_map("[a-z0-9_]{1,8}", 0u64..100_000, 0..8),
            ts in 0u64..u64::MAX,
            bps_raw in 0u32..20_000,
        ) {
            let env = JsonEnvelope::v1(
                ToolName::Stride,
                "stride.history.v1",
                Millis::new(ts),
                SamplePayload {
                    cpu_bps: BasisPoints::clamped(bps_raw),
                    latency_us: Micros::new(12),
                    rss_bytes: ByteCount::new(1024),
                    tags: entries,
                },
            );
            let a = to_canonical_json(&env).unwrap();
            let b = to_canonical_json(&env).unwrap();
            prop_assert_eq!(&a, &b);

            let line = to_jsonl_line(&env).unwrap();
            prop_assert!(line.ends_with('\n'));
            prop_assert_eq!(line.matches('\n').count(), 1);
            prop_assert!(!line.contains('\r'));

            let pretty_a = to_canonical_json_pretty(&env).unwrap();
            let pretty_b = to_canonical_json_pretty(&env).unwrap();
            prop_assert_eq!(pretty_a, pretty_b);
        }
    }
}

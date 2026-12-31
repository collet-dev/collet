//! Tier 0 pure schema-locked `--json` / `--jsonl` contract crate (RFC-0001 §3.2).
//!
//! Locked at `effects = []` and `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

pub mod encode;
pub mod envelope;
pub mod loc;
pub mod units;

pub use encode::{
    CanonicalMap, SchemaError, to_canonical_json, to_canonical_json_pretty, to_jsonl_line,
    write_jsonl,
};
pub use envelope::{
    EXIT_ERROR, EXIT_FAILURE, EXIT_NEGATIVE, EXIT_OK, EXIT_SIGINT, EXIT_USAGE, ErrorEnvelope,
    JsonEnvelope, ToolName, WireError,
};
pub use loc::{COLLET_LOC_SCHEMA_V1, ColletLocV1, LocSeverity, format_loc_nul, format_loc_text};
pub use units::{BasisPoints, ByteCount, Micros, Millis, SchemaVersion};

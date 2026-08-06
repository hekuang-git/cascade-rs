//! Error type for the whole optimizer.

use thiserror::Error;

/// All optimizer errors.
///
/// Deliberately a single flat enum: at this scale a taxonomy would be
/// ceremony, and `#[from]` lets `?` convert `serde_json::Error` for free.
/// (Not `Clone`: `serde_json::Error` isn't `Clone`, and nothing here needs
/// to clone errors.)
#[derive(Debug, Error)]
pub enum OptimizerError {
    /// JSON (de)serialization failed.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),

    /// The plan JSON references an operator we don't know.
    #[error("unknown operator: {op}")]
    UnknownOperator {
        /// The offending `"op"` value.
        op: String,
    },

    /// A structurally invalid plan (wrong child count, etc.).
    #[error("invalid plan: {0}")]
    InvalidPlan(String),

    /// A memo internal invariant was violated (dedup mismatch, dangling
    /// id, ...).
    #[error("memo integrity error: {0}")]
    Memo(String),
}

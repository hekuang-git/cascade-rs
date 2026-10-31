//! Error type for the whole optimizer.

use crate::plan::LogicOp;
use thiserror::Error;

/// Why a plan was rejected at the register boundary. Deliberately
/// minimal: everything the type system already makes unrepresentable
/// (cycles, missing fields, physical ops in a logical plan) is caught
/// elsewhere, so no variants exist for those.
#[derive(Debug, thiserror::Error)]
pub enum InvalidPlanReason {
    #[error("operator {op:?} expects {expected} children but got {actual}")]
    ChildCountMismatch {
        op: LogicOp,
        expected: usize,
        actual: usize,
    },

    #[error("other invalid plan: {0}")]
    Other(String),
}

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
    InvalidPlan(#[from] InvalidPlanReason),

    #[error("invalid member: {0}")]
    InvalidMember(String),

    /// A memo internal invariant was violated (dedup mismatch, dangling
    /// id, ...).
    #[error("memo integrity error: {0}")]
    Memo(String),
}

//! Logical (algebraic) operators.
//!
//! One enum plus one payload struct per operator — the same
//! enum-with-payload pattern as the `Expr` layer: a C++ operator
//! subclass maps to `LogicOp::Variant(PayloadOp)`. The internally
//! tagged serde representation keeps the JSON flat — the payload's
//! fields merge into one object with the tag:
//!
//! ```text
//! #[serde(rename_all = "snake_case")]
//! enum JoinType { Inner }   // more later; the Step-4 rules only care about Inner
//!
//! struct ScanOp   { table: String }            // {"op":"scan","table":"t1"}
//! struct FilterOp { predicate: Expr }          // {"op":"filter","predicate":{...}}
//! struct JoinOp   { join_type: JoinType,       // {"op":"join","join_type":"inner",
//!                  predicate: Expr }           //  "predicate":{...}}
//!
//! #[serde(tag = "op", rename_all = "snake_case")]
//! enum LogicOp { Scan(ScanOp), Filter(FilterOp), Join(JoinOp) }
//! ```
//!
//! Notes:
//! - Derives: `Debug, Clone, PartialEq, Serialize, Deserialize` on
//!   everything; `JoinType` also takes `Copy` (cheap token).
//! - Child counts (scan=0, filter=1, join=2) are NOT expressible in
//!   these types; register validates them in Step 3.
//! - TODO: a `Project` operator (`ProjectOp { exprs: Vec<Expr> }`) is
//!   still missing — add it when something first needs it.

use serde::{Deserialize, Serialize};

use super::expr::Expr;

/// Join flavors. Only inner joins exist so far; the Step-4 rules match
/// on `JoinType::Inner` explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinType {
    Inner,
}

/// Payload of a logical join: join flavor plus the join condition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoinOp {
    pub join_type: JoinType,
    pub predicate: Expr,
}

/// Payload of a logical filter: the residual predicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterOp {
    pub predicate: Expr,
}

/// Payload of a logical scan: the source relation.
///
/// `table` is a RELATION KEY, not necessarily a bare table name: the
/// producer (everything before the optimizer) is expected to emit one
/// unique key per range instance — alias-qualified if needed (`t1#0`,
/// `t1#1` for a self-join). The memo interns keys into dense
/// `TableId`s at registration, so analysis and rules never compare
/// strings. When a real catalog lands, this field becomes a `TableId`
/// and JSON parsing moves behind a wire type; analysis code already
/// speaks ids, so that migration is mechanical.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanOp {
    pub table: String,
}

/// Payload of a logical projection: selections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProjectOp {
    pub outputs: Vec<Expr>,
}

/// A logical (algebraic) operator payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LogicOp {
    Join(JoinOp),
    Filter(FilterOp),
    Scan(ScanOp),
    Project(ProjectOp),
}

impl ScanOp {
    /// Scan a relation key.
    pub fn new(table: impl Into<String>) -> Self {
        Self {
            table: table.into(),
        }
    }
}

impl FilterOp {
    /// Filter by `predicate`.
    pub fn new(predicate: Expr) -> Self {
        Self { predicate }
    }
}

impl JoinOp {
    /// Join with the given flavor and condition.
    pub fn new(join_type: JoinType, predicate: Expr) -> Self {
        Self {
            join_type,
            predicate,
        }
    }
}

impl ProjectOp {
    /// Project `outputs`.
    pub fn new(outputs: Vec<Expr>) -> Self {
        Self { outputs }
    }
}

impl LogicOp {
    pub fn scan(table: impl Into<String>) -> Self {
        Self::Scan(ScanOp::new(table))
    }

    pub fn filter(predicate: Expr) -> Self {
        Self::Filter(FilterOp::new(predicate))
    }

    pub fn join(join_type: JoinType, predicate: Expr) -> Self {
        Self::Join(JoinOp::new(join_type, predicate))
    }

    pub fn project(outputs: Vec<Expr>) -> Self {
        Self::Project(ProjectOp::new(outputs))
    }

    pub fn expected_child_count(&self) -> usize {
        match self {
            LogicOp::Scan(_) => 0,
            LogicOp::Filter(_) | LogicOp::Project(_) => 1,
            LogicOp::Join(_) => 2,
        }
    }
}

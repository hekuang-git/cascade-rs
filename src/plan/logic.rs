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

/// Payload of a logical scan: the source table.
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

impl LogicOp {
    pub fn expected_child_count(&self) -> usize {
        match self {
            LogicOp::Scan(_) => 0,
            LogicOp::Filter(_) | LogicOp::Project(_) => 1,
            LogicOp::Join(_) => 2,
        }
    }
}

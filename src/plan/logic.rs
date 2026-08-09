//! Logical (algebraic) operators.
//!
//! # TODO: Step 1 — implement per this contract
//!
//! ```text
//! #[serde(rename_all = "snake_case")]
//! enum JoinType { Inner }   // more later; all Step-4 rules only care about Inner
//!
//! #[serde(tag = "op", rename_all = "snake_case")]
//! enum LogicOp {
//!     Scan    { table: String },                 // {"op":"scan","table":"t1"}
//!     Filter  { predicate: Expr },         // {"op":"filter","predicate":{...}}
//!     Project { exprs: Vec<Expr> },        // {"op":"project","exprs":[...]}
//!     Join    { join_type: JoinType, predicate: Expr },
//!                                                // {"op":"join","join_type":"inner","predicate":{...}}
//! }
//! ```
//!
//! Notes:
//! - Derive `Debug, Clone, PartialEq, Serialize, Deserialize` on both.
//!   `JoinType` must ALSO be `Copy` — the test does
//!   `assert_eq!(*join_type, JoinType::Inner)`, which moves out of a
//!   borrow unless the type is `Copy`.
//! - Child-count rules (scan=0, filter/project=1, join=2 children) are NOT
//!   expressible in these types; the binder validates them in Step 3.
//!   Serde would need a custom `Deserialize` per variant to do it here —
//!   not worth it.
//! - Import `Expr` from the sibling `expr` module.
//! - Placeholder stubs below, to be replaced.

use serde::{Deserialize, Serialize};

pub use super::expr::Expr;

/// TODO: join types — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinType {
    Inner,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JoinOp {
    pub join_type: JoinType,
    pub predicate: Expr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilterOp {
    pub predicate: Expr,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScanOp {
    pub table: String,
}

/// TODO: logical operators — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LogicOp {
    Join(JoinOp),
    Filter(FilterOp),
    Scan(ScanOp),
}

//! Value-level expressions: predicates, join conditions, projection
//! expressions.
//!
//! Kept intentionally tiny — this project optimizes *plans*; it does not do
//! semantic analysis. Just enough structure for rules to inspect join keys
//! and filter columns.
//!
//! Naming rule: the word `Op` belongs exclusively to the relational-operator
//! layer (`LogicOp`, `PhysicalOp`, `Operator`). Everything in this layer is
//! an `Expr`. The Rust translation of db3's `Expr` class hierarchy is one
//! enum whose variants wrap payload structs — a C++ subclass becomes
//! `Expr::Variant(PayloadExpr)`.
//!
//! # TODO: Step 1 — implement per this contract
//!
//! ```text
//! #[serde(rename_all = "snake_case")]   // unit enum -> plain strings: "eq", "and", ...
//! enum BinaryKind { And, Or, Eq, Ne, Lt, Le, Gt, Ge }
//!
//! struct ColumnExpr { table: String, name: String }
//! struct LiteralExpr { value: serde_json::Value }
//! struct BinaryExpr {
//!     kind:  BinaryKind,
//!     left:  Box<Expr>,
//!     right: Box<Expr>,
//! }
//!
//! #[serde(tag = "type", rename_all = "snake_case")]
//! enum Expr {
//!     Column(ColumnExpr),    // {"type":"column","table":"t1","name":"id"}
//!     Literal(LiteralExpr),  // {"type":"literal","value":18}
//!     Binary(BinaryExpr),    // {"type":"binary","kind":"eq","left":...,"right":...}
//! }
//! ```
//!
//! Notes:
//! - The JSON stays FLAT even though payloads are separate structs:
//!   internally-tagged enums merge a newtype variant's struct fields into
//!   one object together with the tag.
//! - Derive `Debug, Clone, PartialEq, Serialize, Deserialize` on ALL FIVE
//!   types; `BinaryKind` is fieldless, so also take `Copy`.
//! - Why no `Eq`/`Hash` here? `serde_json::Value` can contain floats.
//!   Memo fingerprinting (Step 2) will hash *canonical JSON strings*
//!   instead — that sidesteps this entirely.
//! - Why `Box` on `left`/`right`? Try removing it and read the compiler's
//!   "recursive type has infinite size" error (E0072). Worth experiencing
//!   once, on purpose.
//! - Placeholder stubs below, to be replaced.

use serde::{Deserialize, Serialize};

/// TODO: binary expression kinds — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryKind {
    Eq,
    Lt,
    Gt,
    Le,
    Ge,
    Ne,
    And,
    Or,
}

/// TODO: column reference — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnExpr {
    pub table: String,
    pub name: String,
}

/// TODO: literal constant — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiteralExpr {
    pub value: serde_json::Value,
}

/// TODO: binary expression node — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinaryExpr {
    pub kind: BinaryKind,
    pub left: Box<Expr>,
    pub right: Box<Expr>,
}

/// TODO: expression tree — see the contract above.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Expr {
    Binary(BinaryExpr),
    Column(ColumnExpr),
    Literal(LiteralExpr),
}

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
//! # Shape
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
//! - Why `Box` on `left`/`right`? Without it the compiler rejects the
//!   recursive definition with E0072 ("recursive type has infinite
//!   size") — heap indirection breaks the size cycle.

use serde::{Deserialize, Serialize};

/// Binary operator tokens carried by `BinaryExpr`.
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

/// Column reference: `table.name`.
///
/// `table` is a relation key, not a bare table name — same convention
/// as `ScanOp::table`: the producer emits one unique key per range
/// instance, alias-qualified when the same table appears twice.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnExpr {
    pub table: String,
    pub name: String,
}

/// Literal constant (untyped JSON value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiteralExpr {
    pub value: serde_json::Value,
}

/// Binary expression: `kind(left, right)`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinaryExpr {
    pub kind: BinaryKind,
    pub left: Box<Expr>,
    pub right: Box<Expr>,
}

/// A value-level expression tree.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Expr {
    Binary(BinaryExpr),
    Column(ColumnExpr),
    Literal(LiteralExpr),
}

impl Expr {
    /// A column reference.
    pub fn column(table: impl Into<String>, name: impl Into<String>) -> Self {
        Self::Column(ColumnExpr {
            table: table.into(),
            name: name.into(),
        })
    }

    /// A literal constant (anything serde_json can hold).
    pub fn literal(value: impl Into<serde_json::Value>) -> Self {
        Self::Literal(LiteralExpr {
            value: value.into(),
        })
    }

    /// `kind(left, right)`.
    pub fn binary(kind: BinaryKind, left: Expr, right: Expr) -> Self {
        Self::Binary(BinaryExpr {
            kind,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    /// `left AND right`.
    pub fn and(left: Expr, right: Expr) -> Self {
        Self::binary(BinaryKind::And, left, right)
    }

    /// `left = right`.
    pub fn eq(left: Expr, right: Expr) -> Self {
        Self::binary(BinaryKind::Eq, left, right)
    }
}

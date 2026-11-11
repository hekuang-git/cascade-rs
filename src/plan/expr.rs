//! Value-level expressions, bound form.
//!
//! [`Expr`] is a DAG node: children are [`ExprId`]s into the query's
//! expression pool, never inline trees. Ids break the recursive-size
//! cycle (no `Box` needed) and make structurally equal expressions
//! share one storage location — within one pool, equal ids mean
//! structurally equal expressions.
//!
//! The JSON-boundary mirror lives in [`crate::plan::json`]; lowering is
//! the only place that turns trees into ids.

use serde::{Deserialize, Serialize};

use crate::id::ExprId;
use crate::id::TableId;

/// Binary operator tokens carried by a [`BinaryExpr`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BinaryKind {
    And,
    Or,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// Column reference: `table.name`, with the relation by id.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ColumnExpr {
    pub table: TableId,
    pub name: String,
}

/// Literal constant (untyped JSON value).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiteralExpr {
    pub value: serde_json::Value,
}

/// Binary expression: `kind(left, right)`, children by id.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct BinaryExpr {
    pub kind: BinaryKind,
    pub left: ExprId,
    pub right: ExprId,
}

/// A value-level expression node.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Expr {
    Binary(BinaryExpr),
    Column(ColumnExpr),
    Literal(LiteralExpr),
}

impl Expr {
    /// A column reference.
    pub fn column(table: TableId, name: impl Into<String>) -> Self {
        Self::Column(ColumnExpr {
            table,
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
    pub fn binary(kind: BinaryKind, left: ExprId, right: ExprId) -> Self {
        Self::Binary(BinaryExpr { kind, left, right })
    }

    /// `left AND right`.
    pub fn and(left: ExprId, right: ExprId) -> Self {
        Self::binary(BinaryKind::And, left, right)
    }

    /// `left = right`.
    pub fn eq(left: ExprId, right: ExprId) -> Self {
        Self::binary(BinaryKind::Eq, left, right)
    }

    /// Canonical structural key, used for interning.
    pub fn signature(&self) -> String {
        serde_json::to_string(&serde_json::to_value(self).expect("expr serializes"))
            .expect("value serializes")
    }
}

//! JSON-boundary plan types.
//!
//! These are the shapes serde reads and writes: expressions are inline
//! trees (`Box`-linked) and scans carry relation keys as strings.
//! Everything downstream of lowering works on the bound types in
//! `plan::{expr, logic, physical}`, where expressions are ids into the
//! query's pool.
//!
//! The two layers exist because a pool cannot be deserialized into: the
//! parser has to see a tree before ids can be assigned. Keeping the
//! wire shapes separate also keeps the optimizer's types free of serde
//! concerns they do not need.
//!
//! Expression identity is structural and syntactic — no normalization
//! is applied when lowering (`1+3` and `3+1` are distinct). Producers
//! that want equivalent forms merged must normalize before emitting
//! JSON; see the input contract in the README.

use serde::{Deserialize, Serialize};

use super::expr::{BinaryKind, LiteralExpr};
use super::logic::JoinType;

/// An inline expression tree, as it appears in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum JsonExpr {
    Binary(JsonBinaryExpr),
    Column(JsonColumnExpr),
    Literal(LiteralExpr),
}

/// Column reference at the JSON boundary: relation key and column name.
///
/// `table` is a relation key — unique per range instance, alias-qualified
/// when the same table appears twice — exactly like `JsonScanOp::table`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonColumnExpr {
    pub table: String,
    pub name: String,
}

/// Binary expression with inline children.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonBinaryExpr {
    pub kind: BinaryKind,
    pub left: Box<JsonExpr>,
    pub right: Box<JsonExpr>,
}

/// Payload of a logical join, with an inline predicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonJoinOp {
    pub join_type: JoinType,
    pub predicate: JsonExpr,
}

/// Payload of a logical filter, with an inline predicate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonFilterOp {
    pub predicate: JsonExpr,
}

/// Payload of a logical projection, with inline outputs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonProjectOp {
    pub outputs: Vec<JsonExpr>,
}

/// Payload of a logical scan at the JSON boundary: the relation key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonScanOp {
    pub table: String,
}

/// A logical operator as it appears in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum JsonLogicOp {
    Join(JsonJoinOp),
    Filter(JsonFilterOp),
    Scan(JsonScanOp),
    Project(JsonProjectOp),
}

impl JsonLogicOp {
    pub fn expected_child_count(&self) -> usize {
        match self {
            JsonLogicOp::Scan(_) => 0,
            JsonLogicOp::Filter(_) | JsonLogicOp::Project(_) => 1,
            JsonLogicOp::Join(_) => 2,
        }
    }
}

/// A physical operator as it appears in JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum JsonPhysicalOp {
    HashJoin {
        join_type: JoinType,
        predicate: JsonExpr,
    },
    NestedLoopJoin {
        join_type: JoinType,
        predicate: JsonExpr,
    },
    SeqScan {
        table: String,
    },
    Filter {
        predicate: JsonExpr,
    },
    Project {
        outputs: Vec<JsonExpr>,
    },
}

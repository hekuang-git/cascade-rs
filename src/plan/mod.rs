//! Plan representation.
//!
//! Three layers:
//!
//! - **JSON form** ([`PlanNode<JsonLogicOp>`](PlanNode)): inline
//!   expression trees and relation-key strings; what serde reads and
//!   writes.
//! - **Bound form** ([`LogicOp`], [`PhysicalOp`], [`Operator`]): the
//!   payloads the memo stores. Expressions are [`ExprId`]s into the
//!   query's pool; children are `GroupId`s owned by a memo member.
//! - The generic [`PlanNode`] carries either, so `PlanNode<JsonLogicOp>`
//!   is the input boundary and `PlanNode<PhysicalOp>` the output one.
//!
//! Naming: the word `Op` belongs exclusively to the relational-operator
//! layer (`LogicOp`, `PhysicalOp`, `Operator`); the expression layer uses
//! only `Expr` node names (`Expr`, `ColumnExpr`, `LiteralExpr`,
//! `BinaryExpr`, plus `BinaryKind` for the kind token inside a
//! `BinaryExpr`). Memo-side names follow db3: `Group` and `Member` —
//! the Cascades literature's "group expression" — indexed by
//! `GroupId`/`MemberId`.

mod expr;
mod json;
mod logic;
mod physical;

pub use expr::{BinaryExpr, BinaryKind, ColumnExpr, Expr, LiteralExpr};
pub use json::{
    JsonBinaryExpr, JsonColumnExpr, JsonExpr, JsonFilterOp, JsonJoinOp, JsonLogicOp,
    JsonPhysicalOp, JsonProjectOp, JsonScanOp,
};
pub use logic::{FilterOp, JoinOp, JoinType, LogicOp, ProjectOp, ScanOp};
pub use physical::PhysicalOp;

use serde::{Deserialize, Serialize};

use crate::id::ExprId;
use crate::table::TableId;

/// Unified operator enum: what actually lives in a group expression.
///
/// Logical and physical operators are deliberately two variants of one
/// enum (not two parallel hierarchies), so rules can match against either
/// with a single `match` and the memo needs only one storage type.
///
/// Serialize-only: the memo hashes this enum for dedup (expression ids
/// included), but plans are parsed through the JSON layer instead.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Operator {
    /// A logical (algebraic) operator.
    Logic(LogicOp),
    /// A physical (implementable) operator.
    Physical(PhysicalOp),
}

impl Operator {
    pub fn as_logic(&self) -> Option<&LogicOp> {
        match self {
            Operator::Logic(op) => Some(op),
            Operator::Physical(_) => None,
        }
    }

    pub fn into_logic(self) -> Option<LogicOp> {
        match self {
            Operator::Logic(op) => Some(op),
            Operator::Physical(_) => None,
        }
    }

    pub fn expect_logic(&self) -> &LogicOp {
        self.as_logic().expect("expected logic operator")
    }

    /// Wrap a logical operator.
    pub fn logic(op: LogicOp) -> Self {
        Self::Logic(op)
    }

    /// Wrap a physical operator.
    pub fn physical(op: PhysicalOp) -> Self {
        Self::Physical(op)
    }
}

impl<Op> PlanNode<Op> {
    /// A node with explicit children.
    pub fn new(op: Op, children: Vec<PlanNode<Op>>) -> Self {
        Self { op, children }
    }

    /// A childless node.
    pub fn leaf(op: Op) -> Self {
        Self {
            op,
            children: Vec::new(),
        }
    }
}

/// Constructor shortcuts for logical plans — collapse the
/// `PlanNode → LogicOp → payload` nesting into one call.
impl PlanNode<LogicOp> {
    pub fn scan(table: TableId) -> Self {
        Self::leaf(LogicOp::scan(table))
    }

    pub fn filter(child: PlanNode<LogicOp>, predicate: ExprId) -> Self {
        Self::new(LogicOp::filter(predicate), vec![child])
    }

    pub fn project(child: PlanNode<LogicOp>, outputs: Vec<ExprId>) -> Self {
        Self::new(LogicOp::project(outputs), vec![child])
    }

    pub fn join(
        left: PlanNode<LogicOp>,
        right: PlanNode<LogicOp>,
        join_type: JoinType,
        predicate: ExprId,
    ) -> Self {
        Self::new(LogicOp::join(join_type, predicate), vec![left, right])
    }
}

/// A plan-tree node: an operator payload plus child nodes.
///
/// Generic over the operator set, so the same shape serves
/// `PlanNode<LogicOp>` (optimizer input), `PlanNode<PhysicalOp>`
/// (optimizer output) and debug dumps.
///
/// JSON shape — the operator's `"op"` tag merges flat with `children`:
///
/// ```json
/// { "op": "join", "join_type": "inner", "predicate": { ... }, "children": [ ... ] }
/// ```
///
/// `children` may be omitted when empty (defaults to `[]`), and is skipped
/// on serialization when empty.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlanNode<Op> {
    /// The operator payload of this node. Its fields — including the
    /// `"op"` tag — flatten into this node's JSON object.
    #[serde(flatten)]
    pub op: Op,
    /// Child nodes in evaluation order (first child = left input).
    // NOTE: with `#[serde(flatten)]` on a sibling field, a bare
    // `#[serde(default)]` here would add an `Op: Default` bound to the
    // derived `Deserialize` (flat-map codegen quirk); an explicit path
    // avoids it. Verified by `tests/step1_plan_json.rs`.
    #[serde(default = "Vec::new", skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<PlanNode<Op>>,
}

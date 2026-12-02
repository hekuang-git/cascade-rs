//! Logical (algebraic) operators, bound form.
//!
//! Payloads reference expressions through [`ExprId`]s into the query's
//! pool; the JSON-boundary mirror (inline expression trees) lives in
//! [`crate::plan::json`]. Bound operators serialize — that is what the
//! memo hashes for dedup — but do not deserialize: only the JSON layer
//! knows how to read a plan.

use serde::{Deserialize, Serialize};

use crate::id::ExprId;
use crate::id::TableId;

/// Join flavors. Only inner joins exist so far; the rules match on
/// `JoinType::Inner` explicitly.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JoinType {
    Inner,
    LeftOuter,
    RightOuter,
    FullOuter,
    Semi,
    Anti,
    Cross,
}

/// Payload of a logical scan: the source relation.
///
/// `table` is a RELATION KEY, not necessarily a bare table name: the
/// producer (everything before the optimizer) is expected to emit one
/// unique key per range instance — alias-qualified if needed (`t1#0`,
/// `t1#1` for a self-join). The catalog interns keys into dense
/// `TableId`s at lowering, so analysis and rules never compare
/// strings.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ScanOp {
    pub table: TableId,
}

/// Payload of a logical join: flavor plus the ON condition as a CNF
/// list of conjuncts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct JoinOp {
    pub join_type: JoinType,
    pub conjuncts: Vec<ExprId>,
}

/// Payload of a logical filter: the WHERE condition as a CNF list of
/// conjuncts.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct FilterOp {
    pub conjuncts: Vec<ExprId>,
}

/// Canonical order for a conjunct list: sorted by expression id, no
/// duplicates. AND is associative, commutative and idempotent, so this
/// is a representation normalization, not a semantic rewrite.
pub fn normalize_conjuncts(conjuncts: &mut Vec<ExprId>) {
    conjuncts.sort_unstable();
    conjuncts.dedup();
}

/// Payload of a logical projection: output expression ids.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ProjectOp {
    pub outputs: Vec<ExprId>,
}

/// A logical (algebraic) operator payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum LogicOp {
    Join(JoinOp),
    Filter(FilterOp),
    Scan(ScanOp),
    Project(ProjectOp),
}

impl ScanOp {
    /// Scan a relation.
    pub fn new(table: TableId) -> Self {
        Self { table }
    }
}

impl JoinOp {
    /// Join with the given flavor and CNF condition.
    pub fn new(join_type: JoinType, mut conjuncts: Vec<ExprId>) -> Self {
        normalize_conjuncts(&mut conjuncts);
        Self {
            join_type,
            conjuncts,
        }
    }
}

impl FilterOp {
    /// Filter by the given CNF condition.
    pub fn new(mut conjuncts: Vec<ExprId>) -> Self {
        normalize_conjuncts(&mut conjuncts);
        debug_assert!(!conjuncts.is_empty(), "a filter needs a predicate");
        Self { conjuncts }
    }
}

impl ProjectOp {
    /// Project `outputs`.
    pub fn new(outputs: Vec<ExprId>) -> Self {
        Self { outputs }
    }
}

impl LogicOp {
    pub fn scan(table: TableId) -> Self {
        Self::Scan(ScanOp::new(table))
    }

    pub fn filter(conjuncts: Vec<ExprId>) -> Self {
        Self::Filter(FilterOp::new(conjuncts))
    }

    pub fn join(join_type: JoinType, conjuncts: Vec<ExprId>) -> Self {
        Self::Join(JoinOp::new(join_type, conjuncts))
    }

    pub fn project(outputs: Vec<ExprId>) -> Self {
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

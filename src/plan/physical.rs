//! Physical (implementable) operators.
//!
//! Self-contained payloads: every variant carries everything the final
//! plan JSON needs, so extraction is a flat map and serde stays flat.
//! Whatever a physical operator needs from its logical twin is CLONED
//! at implementation time (see rule/implementation.rs) — no embedded
//! logic node, no second source of truth that can drift from the
//! group's logical members.

use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::logic::JoinType;

/// A physical (implementable) operator payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PhysicalOp {
    /// Hash join. ALWAYS builds on its LEFT child — choosing the build
    /// side is JoinCommute's job, which is the whole point of this demo.
    /// Carries the join condition so the output plan is complete.
    HashJoin {
        join_type: JoinType,
        predicate: Expr,
    },
    /// Nested-loop join: fallback for non-equi joins. Carries the join
    /// condition for the same reason as HashJoin.
    NestedLoopJoin {
        join_type: JoinType,
        predicate: Expr,
    },
    /// Sequential table scan.
    SeqScan { table: String },
    /// A filter that survived pushdown into the physical plan.
    Filter { predicate: Expr },
    /// A projection carried into the physical plan.
    Project { outputs: Vec<Expr> },
}

impl PhysicalOp {
    pub fn hash_join(join_type: JoinType, predicate: Expr) -> Self {
        Self::HashJoin {
            join_type,
            predicate,
        }
    }

    pub fn nested_loop_join(join_type: JoinType, predicate: Expr) -> Self {
        Self::NestedLoopJoin {
            join_type,
            predicate,
        }
    }

    pub fn seq_scan(table: impl Into<String>) -> Self {
        Self::SeqScan {
            table: table.into(),
        }
    }

    pub fn filter(predicate: Expr) -> Self {
        Self::Filter { predicate }
    }

    pub fn project(outputs: Vec<Expr>) -> Self {
        Self::Project { outputs }
    }
}

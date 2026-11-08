//! Physic (physical) operators, bound form.
//!
//! The type names spell it `Physic` to match db3; prose keeps the
//! English adjective.
//!
//! Self-contained payloads: every variant carries everything the final
//! plan needs, with expressions referenced by id. Whatever a physical
//! operator needs from its logical twin is copied at implementation
//! time — no embedded logic node, no second source of truth that can
//! drift from the group's logical members.
//!
//! Like the bound logical operators these serialize (for the memo's
//! dedup fingerprint) but do not deserialize; the output boundary is
//! built from [`crate::plan::json`] types during extraction.

use serde::Serialize;

use super::logic::JoinType;
use crate::id::ExprId;
use crate::id::TableId;

/// A physical (implementable) operator payload.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PhysicOp {
    /// Hash join. ALWAYS builds on its LEFT child — choosing the build
    /// side is JoinCommute's job, which is the whole point of this demo.
    HashJoin {
        join_type: JoinType,
        predicate: ExprId,
    },
    /// Nested-loop join: fallback for non-equi joins.
    NestedLoopJoin {
        join_type: JoinType,
        predicate: ExprId,
    },
    /// Sequential table scan.
    SeqScan { table: TableId },
    /// A filter that survived pushdown into the physical plan.
    Filter { predicate: ExprId },
    /// A projection carried into the physical plan.
    Project { outputs: Vec<ExprId> },
}

impl PhysicOp {
    pub fn hash_join(join_type: JoinType, predicate: ExprId) -> Self {
        Self::HashJoin {
            join_type,
            predicate,
        }
    }

    pub fn nested_loop_join(join_type: JoinType, predicate: ExprId) -> Self {
        Self::NestedLoopJoin {
            join_type,
            predicate,
        }
    }

    pub fn seq_scan(table: TableId) -> Self {
        Self::SeqScan { table }
    }

    pub fn filter(predicate: ExprId) -> Self {
        Self::Filter { predicate }
    }

    pub fn project(outputs: Vec<ExprId>) -> Self {
        Self::Project { outputs }
    }
}

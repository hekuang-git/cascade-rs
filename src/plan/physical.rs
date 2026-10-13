//! Physical (implementable) operators.
//!
//! Operators that can actually run. Unlike `LogicOp` (one payload struct
//! per variant), these carry one or two fields each and stay as plain
//! struct variants until a payload needs to be shared or referenced on
//! its own.
//!
//! ```text
//! #[serde(tag = "op", rename_all = "snake_case")]
//! enum PhysicalOp {
//!     SeqScan        { table: String },  // {"op":"seq_scan","table":"t1"}
//!     Filter         { predicate: Expr },// residual filters that survived pushdown
//!     HashJoin       { join_type: JoinType },
//!     NestedLoopJoin { join_type: JoinType }, // fallback for non-equi joins
//! }
//! ```
//!
//! Same derives as `LogicOp`; `JoinType` / `Expr` come from the sibling
//! modules (`logic`, `expr`).

use serde::{Deserialize, Serialize};

use super::expr::Expr;
use super::logic::JoinType;

/// A physical (implementable) operator payload.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum PhysicalOp {
    /// Hash join. ALWAYS builds on its LEFT child — choosing the build
    /// side is JoinCommute's job, which is the whole point of this demo.
    HashJoin {
        join_type: JoinType,
    },
    /// Nested-loop join: fallback for non-equi joins.
    NestedLoopJoin {
        join_type: JoinType,
    },
    /// Sequential table scan.
    SeqScan {
        table: String,
    },
    /// A filter that survived pushdown into the physical plan.
    Filter {
        predicate: Expr,
    },

    Project {
        outputs: Vec<Expr>,
    },
}

impl PhysicalOp {
    pub fn hash_join(join_type: JoinType) -> Self {
        Self::HashJoin { join_type }
    }

    pub fn nested_loop_join(join_type: JoinType) -> Self {
        Self::NestedLoopJoin { join_type }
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

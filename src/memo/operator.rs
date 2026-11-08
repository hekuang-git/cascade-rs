//! The payload a memo member stores.
//!
//! Logical and physic operators share one enum so a member slot can hold
//! either: exploration rules add logic alternatives, implementation
//! rules add physic twins, and both live in the same equivalence group.
//! This is a memo-layer type — the JSON boundary never sees it.

use serde::Serialize;

use crate::plan::{LogicOp, PhysicOp};

/// Unified operator enum: what actually lives in a group expression.
///
/// Serialize-only: the memo hashes this enum for dedup (expression ids
/// included), but plans are parsed through the JSON layer instead.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum Operator {
    /// A logical (algebraic) operator.
    Logic(LogicOp),
    /// A physic (implementable) operator.
    Physic(PhysicOp),
}

impl Operator {
    pub fn as_logic(&self) -> Option<&LogicOp> {
        match self {
            Operator::Logic(op) => Some(op),
            Operator::Physic(_) => None,
        }
    }

    pub fn into_logic(self) -> Option<LogicOp> {
        match self {
            Operator::Logic(op) => Some(op),
            Operator::Physic(_) => None,
        }
    }

    pub fn expect_logic(&self) -> &LogicOp {
        self.as_logic().expect("expected logic operator")
    }

    /// Wrap a logical operator.
    pub fn logic(op: LogicOp) -> Self {
        Self::Logic(op)
    }

    /// Wrap a physic operator.
    pub fn physic(op: PhysicOp) -> Self {
        Self::Physic(op)
    }
}

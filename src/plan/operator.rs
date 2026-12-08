//! The unified operator payload.
//!
//! A memo member stores either a logical or a physic operator; this enum
//! is the shared vocabulary for that slot. It lives in the plan layer
//! because it is just the sum of [`LogicOp`] and [`PhysicOp`] — the memo
//! stores it, rules rewrite it, and extraction reads it, so it is not a
//! memo-private type. The JSON boundary never sees it.

use serde::Serialize;

use super::{LogicOp, PhysicOp};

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

    pub fn is_logic(&self) -> bool {
        matches!(self, Operator::Logic(_))
    }

    pub fn is_physic(&self) -> bool {
        matches!(self, Operator::Physic(_))
    }
}

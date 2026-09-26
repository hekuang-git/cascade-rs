//! Register: the gate between parsed JSON plans and the Memo.
//!
//! "Register" is the standard verb for this operation — Calcite's
//! `VolcanoPlanner.register(RelNode)` does exactly this; Graefe's thesis
//! calls it "integrate the query tree into the memo".
//!
//! Two jobs, in order:
//!
//! 1. **Validate arity.** The serde types cannot express child counts
//!    (see plan/logic.rs), so register is the single chokepoint that
//!    rejects structurally invalid plans: scan 0 children, filter 1,
//!    project 1, join 2. Violations come back as
//!    `OptimizerError::InvalidPlan`, with the operator and the
//!    expected-vs-actual counts in the message.
//! 2. **Register.** Delegate to `Memo::add_plan`, which already does
//!    the bottom-up, dedup-reusing insert, and hand back the root
//!    group.
//!
//! The whole tree is validated BEFORE the memo is touched: a deeply
//! nested invalid plan must leave the memo exactly as it was —
//! validate-before-mutate, the same rule as `Memo::add_member`.
//!
//! # TODO: Step 3 — implement per this contract
//!
//! ```text
//! /// Recursively check child counts. Ok(()) iff the whole tree is
//! /// well-formed.
//! pub fn validate(plan: &PlanNode<LogicOp>) -> Result<(), OptimizerError>;
//!
//! /// Validate the plan, then register it with the memo. Returns the
//! /// root group. On validation failure the memo is untouched.
//! pub fn register(
//!     plan: &PlanNode<LogicOp>,
//!     memo: &mut Memo,
//! ) -> Result<GroupId, OptimizerError>;
//! ```
//!
//! Notes:
//! - The arity table is one `match` on `LogicOp` — one arm per operator
//!   (`Project` already has a slot from the Step-1 follow-up).
//! - `register` stays two lines on purpose. Resist merging validation
//!   into the memo: the memo trusts its callers (rules insert into
//!   EXISTING groups with resolved children), while plans are the
//!   untrusted boundary.
//! - Unknown operators never reach register: serde rejects them at
//!   parse time (step-1 test `physical_op_rejected_as_logical`).
//! - Placeholder stubs below, to be replaced.

use crate::error::OptimizerError;
use crate::id::GroupId;
use crate::memo::Memo;
use crate::plan::{LogicOp, PlanNode};

/// TODO: arity validation — see the contract above.
pub fn validate(plan: &PlanNode<LogicOp>) -> Result<(), OptimizerError> {
    todo!("arity validation")
}

/// TODO: validate + register — see the contract above.
pub fn register(plan: &PlanNode<LogicOp>, memo: &mut Memo) -> Result<GroupId, OptimizerError> {
    todo!("validate, then memo.add_plan")
}

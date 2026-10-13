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
//! - The arity table lives on `LogicOp::expected_child_count` — adding
//!   an operator forces an arm there, so a new operator cannot sneak
//!   past arity.
//! - `register` stays two lines on purpose. Resist merging validation
//!   into the memo: the memo trusts its callers (rules insert into
//!   EXISTING groups with resolved children), while plans are the
//!   untrusted boundary.
//! - Unknown operators never reach register: serde rejects them at
//!   parse time (step-1 test `physical_op_rejected_as_logical`).

use crate::error::{InvalidPlanReason, OptimizerError};
use crate::id::GroupId;
use crate::memo::Memo;
use crate::plan::{LogicOp, Operator, PlanNode};

/// Recursively check child counts. Ok(()) iff the whole tree is
/// well-formed.
pub fn validate(plan: &PlanNode<LogicOp>) -> Result<(), OptimizerError> {
    let expected = plan.op.expected_child_count();
    let actual = plan.children.len();

    if actual != expected {
        return Err(OptimizerError::InvalidPlan(
            InvalidPlanReason::ChildCountMismatch {
                op: plan.op.clone(),
                expected,
                actual,
            },
        ));
    }

    plan.children.iter().try_for_each(validate)
}

fn to_operator_plan(node: &PlanNode<LogicOp>) -> PlanNode<Operator> {
    PlanNode {
        op: Operator::Logic(node.op.clone()),
        children: node.children.iter().map(to_operator_plan).collect(),
    }
}

/// Validate the plan, then register it with the memo. Returns the root
/// group. On validation failure the memo is untouched.
pub fn register(plan: &PlanNode<LogicOp>, memo: &mut Memo) -> Result<GroupId, OptimizerError> {
    validate(plan)?;
    intern_scans(plan, memo);
    memo.add_plan(&to_operator_plan(plan))
}

/// Give every scan's relation key a dense id up front, so analysis
/// later only ever compares numbers.
fn intern_scans(plan: &PlanNode<LogicOp>, memo: &mut Memo) {
    if let LogicOp::Scan(scan) = &plan.op {
        memo.intern_table(&scan.table);
    }
    for child in &plan.children {
        intern_scans(child, memo);
    }
}

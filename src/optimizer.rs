//! Single-threaded optimizer driver.
//!
//! The reference implementation of the Cascades loop:
//!
//! 1. **explore** — apply every [`RuleKind::Exploration`] rule to every
//!    member until a full pass inserts nothing;
//! 2. **implement** — apply [`RuleKind::Implementation`] rules once per
//!    member;
//! 3. **cost** — walk groups children-first, compute each physic
//!    member's cost from its children's best costs, and store the
//!    cheapest member per request in the group's best table.
//!
//! The global children-first order is what Step 6/7 replace with tasks
//! keyed by `(group, request)`; this driver is the reference.
//!
//! [`RuleKind::Exploration`]: crate::rule::RuleKind::Exploration
//! [`RuleKind::Implementation`]: crate::rule::RuleKind::Implementation
//!
//! # TODO: Step 5 — implement `optimize` per this contract.

use crate::cost::CostModel;
use crate::error::OptimizerError;
use crate::id::GroupId;
use crate::memo::Memo;
use crate::rule::Rule;

/// Drives exploration, implementation and cost selection.
pub struct Optimizer<M: CostModel> {
    rules: Vec<Box<dyn Rule>>,
    cost_model: M,
}

impl<M: CostModel> Optimizer<M> {
    pub fn new(rules: Vec<Box<dyn Rule>>, cost_model: M) -> Self {
        Self { rules, cost_model }
    }

    /// Run the reference pipeline on `root`.
    pub fn optimize(&mut self, memo: &mut Memo, root: GroupId) -> Result<(), OptimizerError> {
        let _ = (&self.rules, &self.cost_model, memo, root);
        todo!("step 5: explore, implement, then derive best costs")
    }
}

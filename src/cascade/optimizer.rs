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
//! Exploration and implementation are implemented here; the cost pass is
//! the remaining Step-5 TODO. The children-first order is local to that
//! pass — it is not a stored topology, and Step 6/7 replace it with task
//! dependencies keyed by `(group, request)`.
//!
//! [`RuleKind::Exploration`]: crate::rule::RuleKind::Exploration
//! [`RuleKind::Implementation`]: crate::rule::RuleKind::Implementation

use super::cost::CostModel;
use crate::error::OptimizerError;
use crate::id::{GroupId, MemberId};
use crate::memo::Memo;
use crate::rule::{Rule, RuleKind};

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
        self.explore(memo)?;
        self.implement(memo)?;
        self.derive_costs(memo, root)
    }

    fn explore(&mut self, memo: &mut Memo) -> Result<(), OptimizerError> {
        loop {
            let members = all_members(memo);
            let mut changed = false;
            for member in members {
                for rule in &self.rules {
                    if rule.kind() == RuleKind::Exploration && rule.matches(memo, member) {
                        changed |= rule.apply(memo, member)?;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        Ok(())
    }

    fn implement(&mut self, memo: &mut Memo) -> Result<(), OptimizerError> {
        for member in all_members(memo) {
            for rule in &self.rules {
                if rule.kind() == RuleKind::Implementation && rule.matches(memo, member) {
                    rule.apply(memo, member)?;
                }
            }
        }
        Ok(())
    }

    fn derive_costs(&mut self, memo: &mut Memo, root: GroupId) -> Result<(), OptimizerError> {
        // TODO: children-first cost derivation.
        //
        // For every group reachable from `root`, in dependency order:
        //   for each physic member:
        //     child_costs = children.map(|g| memo.best(g, request)?.cost)
        //     skip the member if any child has no best yet
        //     cost = self.cost_model.cost(physic_op, &child_costs)
        //   keep the cheapest member per request in memo.set_best(...).
        // Only the default (empty) request exists for now.
        let _ = (&self.cost_model, memo, root);
        Ok(())
    }
}

/// Snapshot of every member currently in the memo. New members inserted
/// during a pass are picked up by the next pass.
fn all_members(memo: &Memo) -> Vec<MemberId> {
    let mut members = Vec::new();
    for index in 0..memo.group_count() {
        members.extend(
            memo.group(GroupId::new(index as u32))
                .members
                .iter()
                .copied(),
        );
    }
    members
}

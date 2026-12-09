//! Single-threaded optimizer driver.
//!
//! The Cascades loop is demand-driven:
//!
//! 1. **explore** a group — apply [`RuleKind::Exploration`] rules to a
//!    fixpoint, exploring child groups first when a rule inspects them;
//! 2. **implement** the group — apply [`RuleKind::Implementation`] rules
//!    once per logic member;
//! 3. **cost** — resolve `(group, request)` on demand: a physic member
//!    maps its parent request to the requests its children must satisfy,
//!    the children are costed first, and the member is compared against
//!    its siblings. The cheapest member per request goes into the group's
//!    best table.
//!
//! Exploration and implementation are per group, not global passes; a
//! group is brought to `Implemented` only when the request walk reaches
//! it. The cost walk is ordinary recursion, not a topology sort: the call
//! stack is the dependency graph. Step 6/7 will make the same recursion
//! explicit as tasks keyed by `(group, request)`.
//!
//! Real properties, enforcers and pruning are later steps.
//!
//! [`RuleKind::Exploration`]: crate::rule::RuleKind::Exploration
//! [`RuleKind::Implementation`]: crate::rule::RuleKind::Implementation

use std::collections::HashMap;

use super::cost::{Cost, CostModel};
use super::property::Request;
use crate::error::OptimizerError;
use crate::id::GroupId;
use crate::memo::{Best, GroupPhase, Memo};
use crate::plan::Operator;
use crate::rule::{Rule, RuleKind};

/// Local state of one `(group, request)` during the cost pass.
///
/// A successful request is not stored here: it is memoized in
/// [`Memo::best`]. This map only tracks the two transient states
/// recursion needs to terminate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestState {
    /// The request is on the current recursion stack.
    Computing,
    /// No physic member can satisfy the request.
    Failed,
}

type RequestKey = (GroupId, Request);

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
    ///
    /// Completed `(group, request)` entries are reused: a fresh memo
    /// starts with an empty best table, and a caller that mutates the
    /// memo between passes invalidates the affected results first
    /// ([`Memo::clear_best`]). The driver does not wipe the whole table
    /// itself.
    pub fn optimize(&mut self, memo: &mut Memo, root: GroupId) -> Result<(), OptimizerError> {
        let mut states = HashMap::new();
        self.optimize_group(memo, root, Request::default_request(), &mut states)?;
        Ok(())
    }

    /// Bring one group to `Implemented` on demand.
    ///
    /// Exploration is child-first for the groups a rule may inspect:
    /// `FilterPushdown` reads the join alternatives in its child group,
    /// so that child has to be explored before the filter group's rules
    /// run. Costs are not computed here; the request walk implements
    /// child groups lazily as it reaches them.
    fn ensure_group_ready(
        &mut self,
        memo: &mut Memo,
        group: GroupId,
    ) -> Result<(), OptimizerError> {
        self.ensure_explored(memo, group)?;

        match memo.group(group).phase {
            GroupPhase::Explored => {
                memo.group_mut(group).phase = GroupPhase::Implementing;
                self.apply_implementation_rules(memo, group)?;
                memo.group_mut(group).phase = GroupPhase::Implemented;
                Ok(())
            }
            GroupPhase::Implementing => Err(OptimizerError::Memo(format!(
                "group {group} implementation cycle"
            ))),
            GroupPhase::Implemented => Ok(()),
            GroupPhase::Unexplored | GroupPhase::Exploring => {
                unreachable!("ensure_explored leaves the group explored or implemented")
            }
        }
    }

    /// Apply exploration rules to `group` until a full pass adds nothing.
    /// Child groups are explored between passes so a rule that inspects
    /// them sees their complete alternative set.
    fn ensure_explored(&mut self, memo: &mut Memo, group: GroupId) -> Result<(), OptimizerError> {
        match memo.group(group).phase {
            GroupPhase::Unexplored => {
                memo.group_mut(group).phase = GroupPhase::Exploring;
                loop {
                    for child in child_groups(memo, group) {
                        self.ensure_explored(memo, child)?;
                    }

                    let changed = self.apply_exploration_rules(memo, group)?;
                    let has_unexplored_child = child_groups(memo, group)
                        .into_iter()
                        .any(|child| memo.group(child).phase == GroupPhase::Unexplored);
                    if !changed && !has_unexplored_child {
                        break;
                    }
                }
                memo.group_mut(group).phase = GroupPhase::Explored;
                Ok(())
            }
            GroupPhase::Exploring => Err(OptimizerError::Memo(format!(
                "group {group} exploration cycle"
            ))),
            GroupPhase::Explored | GroupPhase::Implementing | GroupPhase::Implemented => Ok(()),
        }
    }

    fn apply_exploration_rules(
        &mut self,
        memo: &mut Memo,
        group: GroupId,
    ) -> Result<bool, OptimizerError> {
        let members = memo.group(group).members.clone();
        let mut changed = false;
        for member in members {
            if !memo.member(member).operator.is_logic() {
                continue;
            }
            for rule in &self.rules {
                if rule.kind() == RuleKind::Exploration && rule.matches(memo, member) {
                    changed |= rule.apply(memo, member)?;
                }
            }
        }
        Ok(changed)
    }

    fn apply_implementation_rules(
        &mut self,
        memo: &mut Memo,
        group: GroupId,
    ) -> Result<(), OptimizerError> {
        let members = memo.group(group).members.clone();
        for member in members {
            if !memo.member(member).operator.is_logic() {
                continue;
            }
            for rule in &self.rules {
                if rule.kind() == RuleKind::Implementation && rule.matches(memo, member) {
                    rule.apply(memo, member)?;
                }
            }
        }
        Ok(())
    }

    /// Resolve one `(group, request)`, returning the cheapest cost found.
    ///
    /// `None` means the request has no feasible physic plan. The result is
    /// memoized in the group's best table, so later requests for the same
    /// key reuse it instead of walking the subtree again.
    fn optimize_group(
        &mut self,
        memo: &mut Memo,
        group: GroupId,
        request: Request,
        states: &mut HashMap<RequestKey, RequestState>,
    ) -> Result<Option<Cost>, OptimizerError> {
        let key = (group, request);

        if let Some(best) = memo.best(group, request) {
            return Ok(Some(best.cost));
        }
        match states.get(&key) {
            Some(RequestState::Failed) => return Ok(None),
            Some(RequestState::Computing) => {
                return Err(OptimizerError::Memo(format!(
                    "request cycle at {group} for {request:?}"
                )));
            }
            None => {}
        }
        states.insert(key, RequestState::Computing);

        self.ensure_group_ready(memo, group)?;

        let mut best: Option<Best> = None;
        for member in memo.group(group).members.clone() {
            let Operator::Physic(op) = memo.member(member).operator.clone() else {
                continue;
            };
            if !op.properties().satisfies(request) {
                continue;
            }

            let children = memo.member(member).children.clone();
            let child_requests = op.child_requests(request);
            debug_assert_eq!(
                children.len(),
                child_requests.len(),
                "operator/child request arity mismatch"
            );

            let mut child_costs = Vec::with_capacity(children.len());
            let mut feasible = true;
            for (child, child_request) in children.into_iter().zip(child_requests) {
                match self.optimize_group(memo, child, child_request, states)? {
                    Some(cost) => child_costs.push(cost),
                    None => {
                        feasible = false;
                        break;
                    }
                }
            }
            if !feasible {
                continue;
            }

            let cost = self.cost_model.cost(&op, &child_costs);
            if best.is_none_or(|current| cost < current.cost) {
                best = Some(Best { member, cost });
            }
        }

        match best {
            Some(best) => {
                memo.set_best(group, request, best);
                states.remove(&key); // Done: the result now lives in Memo::best
                Ok(Some(best.cost))
            }
            None => {
                states.insert(key, RequestState::Failed);
                Ok(None)
            }
        }
    }
}

/// Snapshot of the child groups referenced by `group`'s members.
/// Duplicates are removed because logic members and their physic twins
/// point at the same children.
fn child_groups(memo: &Memo, group: GroupId) -> Vec<GroupId> {
    let mut children = Vec::new();
    for &member in &memo.group(group).members {
        children.extend(memo.member(member).children.iter().copied());
    }
    children.sort_unstable();
    children.dedup();
    children
}

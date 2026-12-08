//! Single-threaded optimizer driver.
//!
//! The reference implementation of the Cascades loop:
//!
//! 1. **explore** — apply every [`RuleKind::Exploration`] rule to every
//!    member until a full pass inserts nothing;
//! 2. **implement** — apply [`RuleKind::Implementation`] rules once per
//!    member;
//! 3. **cost** — resolve `(group, request)` on demand: a physic member
//!    maps its parent request to the requests its children must satisfy,
//!    the children are costed first, and the member is compared against
//!    its siblings. The cheapest member per request goes into the group's
//!    best table.
//!
//! The cost pass is ordinary recursion, not a topology sort: the call
//! stack is the dependency graph. A small state map only records requests
//! that are still on the stack (a cycle) or have no feasible plan;
//! completed requests live in [`Memo::best`]. Step 6/7 will make the same
//! recursion explicit as tasks keyed by `(group, request)`.
//!
//! Real properties, enforcers and pruning are later steps.
//!
//! [`RuleKind::Exploration`]: crate::rule::RuleKind::Exploration
//! [`RuleKind::Implementation`]: crate::rule::RuleKind::Implementation

use std::collections::HashMap;

use super::cost::{Cost, CostModel};
use super::property::Request;
use crate::error::OptimizerError;
use crate::id::{GroupId, MemberId};
use crate::memo::{Best, Memo};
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
        self.explore(memo)?;
        self.implement(memo)?;

        let mut states = HashMap::new();
        self.optimize_group(memo, root, Request::default_request(), &mut states)?;
        Ok(())
    }

    fn explore(&mut self, memo: &mut Memo) -> Result<(), OptimizerError> {
        loop {
            let members = all_members(memo);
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
            if !changed {
                break;
            }
        }
        Ok(())
    }

    fn implement(&mut self, memo: &mut Memo) -> Result<(), OptimizerError> {
        for member in all_members(memo) {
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

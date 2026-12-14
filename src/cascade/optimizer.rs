//! Single-threaded optimizer driver.
//!
//! The Cascades loop is demand-driven:
//!
//! 1. **explore** a group — apply [`RuleKind::Exploration`] rules to a
//!    fixpoint, exploring child groups first when a rule inspects them;
//! 2. **implement** the group — apply [`RuleKind::Implementation`] rules
//!    once per logic member;
//! 3. **cost** — resolve `(group, request)` on demand: each physic member
//!    becomes a candidate, its child requests are resolved first, and its
//!    exact cost is compared against its siblings.
//!
//! Exploration and implementation are per group, not global passes; a
//! group is brought to `Implemented` only when the request walk reaches
//! it. The cost walk is ordinary recursion, not a topology sort: the call
//! stack is the dependency graph. [`Scheduler`] holds the explicit
//! request/candidate state; step 7 lifts the recursion into tasks over
//! the same state.
//!
//! Real properties, enforcers and eager pruning are later steps.
//!
//! [`RuleKind::Exploration`]: crate::rule::RuleKind::Exploration
//! [`RuleKind::Implementation`]: crate::rule::RuleKind::Implementation

use super::cost::{Cost, CostModel};
use super::property::{PhysicPropertyRules, Request};
use super::scheduler::{Candidate, CandidateStatus, GroupRequestPhase, RequestNode, Scheduler};
use crate::error::OptimizerError;
use crate::id::GroupId;
use crate::memo::{Best, GroupPhase, Memo};
use crate::plan::Operator;
use crate::rule::{Rule, RuleKind};

/// Result of resolving one `(group, request)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum GroupRequestOutcome {
    /// A concrete plan exists at this cost.
    Best { cost: Cost, lower_bound: Cost },
    /// No candidate can produce a plan.
    Failed,
    /// A plan may exist, but it cannot beat the incumbent.
    Pruned,
}

/// Drives exploration, implementation and cost selection.
pub struct Optimizer<M: CostModel> {
    rules: Vec<Box<dyn Rule>>,
    cost_model: M,
    scheduler: Option<Scheduler>,
}

impl<M: CostModel> Optimizer<M> {
    pub fn new(rules: Vec<Box<dyn Rule>>, cost_model: M) -> Self {
        Self {
            rules,
            cost_model,
            scheduler: None,
        }
    }

    /// Search state from the last `optimize` call, for diagnostics.
    pub fn scheduler(&self) -> Option<&Scheduler> {
        self.scheduler.as_ref()
    }

    /// Run the reference pipeline on `root`.
    ///
    /// Completed `(group, request)` entries are reused: a fresh memo
    /// starts with an empty best table, and a caller that mutates the
    /// memo between passes invalidates the affected results first
    /// ([`Memo::clear_best`]). The driver does not wipe the whole table
    /// itself.
    pub fn optimize(&mut self, memo: &mut Memo, root: GroupId) -> Result<(), OptimizerError> {
        let request = Request::default_request();
        let mut scheduler = Scheduler::new((root, request));
        let result = self.optimize_node(memo, &mut scheduler, root, request);
        self.scheduler = Some(scheduler);
        result?;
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

    /// Enumerate the physic members that can satisfy `request`.
    ///
    /// `cost(op, 0...)` is admissible while every child is unresolved,
    /// provided the cost model is non-decreasing in child cost. Enforcers
    /// will become candidates here once real properties exist.
    fn build_candidates(&self, memo: &Memo, group: GroupId, request: Request) -> Vec<Candidate> {
        let mut candidates = Vec::new();
        for member in memo.group(group).members.clone() {
            let Operator::Physic(operator) = memo.member(member).operator.clone() else {
                continue;
            };
            if !operator.properties().satisfies(request) {
                continue;
            }

            let child_requests = operator.child_requests(request);
            debug_assert_eq!(
                memo.member(member).children.len(),
                child_requests.len(),
                "operator/child request arity mismatch"
            );
            let unresolved = vec![Cost::ZERO; child_requests.len()];
            let lower_bound = self.cost_model.cost(&operator, &unresolved);
            candidates.push(Candidate::new(member, child_requests, lower_bound));
        }
        candidates
    }

    /// Resolve one `(group, request)`.
    ///
    /// The node's candidates are ordered by lower bound, so the first
    /// exact cost becomes a useful local best early. A candidate is
    /// pruned by lower bound; its exact cost is only computed when every
    /// child is final.
    fn optimize_node(
        &mut self,
        memo: &mut Memo,
        scheduler: &mut Scheduler,
        group: GroupId,
        request: Request,
    ) -> Result<GroupRequestOutcome, OptimizerError> {
        let key = (group, request);

        if let Some(node) = scheduler.node(key) {
            return Ok(match node.phase {
                GroupRequestPhase::Final => GroupRequestOutcome::Best {
                    cost: node.best_cost().expect("final node has a best"),
                    lower_bound: node.lower_bound.unwrap_or(Cost::ZERO),
                },
                GroupRequestPhase::Failed => GroupRequestOutcome::Failed,
                GroupRequestPhase::Pruned => GroupRequestOutcome::Pruned,
                GroupRequestPhase::WaitingGroup | GroupRequestPhase::Open => {
                    return Err(OptimizerError::Memo(format!(
                        "request {group} {request:?} is already in progress"
                    )));
                }
            });
        }

        if let Some(best) = memo.best(group, request) {
            return Ok(GroupRequestOutcome::Best {
                cost: best.cost,
                // A best carried over from an earlier pass is a concrete
                // plan, not a fresh lower bound for this pass.
                lower_bound: Cost::ZERO,
            });
        }

        if !scheduler.begin(key) {
            return Err(OptimizerError::Memo(format!(
                "request cycle at {group} for {request:?}"
            )));
        }

        self.ensure_group_ready(memo, group)?;

        let mut node = RequestNode::new(key);
        node.candidates = self.build_candidates(memo, group, request);
        node.pending = node.candidates.len();

        if node.candidates.is_empty() {
            node.phase = GroupRequestPhase::Failed;
            scheduler.end(key);
            scheduler.insert_node(node);
            return Ok(GroupRequestOutcome::Failed);
        }

        // Cheap lower bounds first: the first exact cost becomes the local
        // best as early as possible.
        node.candidates
            .sort_by_key(|candidate| (candidate.lower_bound, candidate.member));
        node.recompute_lower_bound();

        if let (Some(lower_bound), Some(incumbent)) = (node.lower_bound, scheduler.incumbent())
            && lower_bound >= incumbent
        {
            node.phase = GroupRequestPhase::Pruned;
            scheduler.end(key);
            scheduler.insert_node(node);
            return Ok(GroupRequestOutcome::Pruned);
        }

        let mut best_cost: Option<Cost> = None;
        for index in 0..node.candidates.len() {
            let candidate_lower_bound = node.candidates[index].lower_bound;
            if best_cost.is_some_and(|best| candidate_lower_bound >= best) {
                node.candidates[index].status = CandidateStatus::PrunedByBest;
                node.pending -= 1;
                continue;
            }
            if scheduler
                .incumbent()
                .is_some_and(|incumbent| candidate_lower_bound >= incumbent)
            {
                node.candidates[index].status = CandidateStatus::PrunedByBound;
                node.bound_pruned = true;
                node.pending -= 1;
                continue;
            }

            let member = node.candidates[index].member;
            let child_requests = node.candidates[index].child_requests.clone();
            let child_groups = memo.member(member).children.clone();
            let Operator::Physic(operator) = memo.member(member).operator.clone() else {
                unreachable!("candidate must reference a physic member");
            };

            let mut candidate = node.candidates[index].clone();

            for (child_index, child_request) in child_requests.iter().enumerate() {
                let child_group = child_groups[child_index];
                match self.optimize_node(memo, scheduler, child_group, *child_request)? {
                    GroupRequestOutcome::Best { cost, lower_bound } => {
                        candidate.cached_child_costs[child_index] = Some(cost);
                        candidate.cached_child_lower_bounds[child_index] = lower_bound;
                        candidate.lower_bound = self
                            .cost_model
                            .cost(&operator, &candidate.cached_child_lower_bounds);

                        if best_cost.is_some_and(|best| candidate.lower_bound >= best) {
                            candidate.status = CandidateStatus::PrunedByBest;
                            break;
                        }
                        if scheduler
                            .incumbent()
                            .is_some_and(|incumbent| candidate.lower_bound >= incumbent)
                        {
                            candidate.status = CandidateStatus::PrunedByBound;
                            node.bound_pruned = true;
                            break;
                        }
                    }
                    GroupRequestOutcome::Failed => {
                        candidate.status = CandidateStatus::Dead;
                        break;
                    }
                    GroupRequestOutcome::Pruned => {
                        candidate.status = CandidateStatus::PrunedByBound;
                        node.bound_pruned = true;
                        break;
                    }
                }
            }

            if candidate.status == CandidateStatus::Waiting {
                let child_costs: Vec<Cost> = candidate
                    .cached_child_costs
                    .iter()
                    .map(|cost| cost.expect("every child has a best"))
                    .collect();
                let exact = self.cost_model.cost(&operator, &child_costs);
                candidate.status = CandidateStatus::Costed { cost: exact };

                if best_cost.is_none_or(|best| exact < best) {
                    best_cost = Some(exact);
                    node.best_candidate = Some(index);
                    if scheduler.is_root(key) {
                        scheduler.update_incumbent(exact);
                    }
                }
            }

            node.candidates[index] = candidate;
            node.pending -= 1;
        }

        node.recompute_lower_bound();

        // A non-root node whose own best already reaches the incumbent
        // cannot improve any parent plan.
        if !scheduler.is_root(key)
            && let (Some(best), Some(incumbent)) = (node.best_cost(), scheduler.incumbent())
            && best >= incumbent
        {
            node.phase = GroupRequestPhase::Pruned;
            scheduler.end(key);
            scheduler.insert_node(node);
            return Ok(GroupRequestOutcome::Pruned);
        }

        let outcome = match node.best_cost() {
            Some(cost) => {
                let candidate =
                    &node.candidates[node.best_candidate.expect("best candidate index")];
                memo.set_best(
                    group,
                    request,
                    Best {
                        member: candidate.member,
                        cost,
                    },
                );
                node.phase = GroupRequestPhase::Final;
                GroupRequestOutcome::Best {
                    cost,
                    lower_bound: node.lower_bound.unwrap_or(Cost::ZERO),
                }
            }
            None if node.bound_pruned => {
                node.phase = GroupRequestPhase::Pruned;
                GroupRequestOutcome::Pruned
            }
            None => {
                node.phase = GroupRequestPhase::Failed;
                GroupRequestOutcome::Failed
            }
        };

        scheduler.end(key);
        scheduler.insert_node(node);
        Ok(outcome)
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

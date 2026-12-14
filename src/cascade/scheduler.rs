//! Request and candidate bookkeeping for the cost walk.
//!
//! The memo owns groups and members; the scheduler owns the per-request
//! search state. A [`RequestNode`] is one `(group, request)` optimization;
//! a [`Candidate`] is one physic member under that request. Their two
//! numbers are deliberately separate:
//!
//! - `lower_bound` is admissible and available from the start; it grows
//!   as child requests resolve;
//! - the exact cost appears only in [`CandidateStatus::Costed`], after
//!   every child is final.
//!
//! Pruning compares lower bounds with the current best or the incumbent;
//! selecting a best candidate only compares exact costs.
//!
//! This is the per-request state, not the task queue yet: step 7 will
//! drive the same nodes and candidates from an explicit worklist with
//! dependency counts.

use std::collections::{HashMap, HashSet};

use super::cost::Cost;
use super::property::Request;
use crate::id::{GroupId, MemberId};

/// Identity of one optimization request.
pub type RequestKey = (GroupId, Request);

/// Lifecycle of one `(group, request)` optimization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupRequestPhase {
    /// Waiting for the group to reach `Implemented`.
    WaitingGroup,
    /// Candidates are enumerated; some are still being costed.
    Open,
    /// Every candidate was costed or pruned.
    Final,
    /// No candidate can produce a plan.
    Failed,
    /// Every remaining candidate is too expensive for the incumbent.
    Pruned,
}

/// Lifecycle and result of one candidate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CandidateStatus {
    /// Waiting for child requests.
    Waiting,
    /// Every child is final; this is the candidate's exact cost.
    Costed { cost: Cost },
    /// A sibling candidate is already at least as cheap.
    PrunedByBest,
    /// The incumbent already beats this candidate's lower bound.
    PrunedByBound,
    /// A child request has no feasible plan.
    Dead,
}

/// One physic alternative under one request.
#[derive(Debug, Clone)]
pub struct Candidate {
    pub member: MemberId,
    pub child_requests: Vec<Request>,
    /// Admissible lower bound for this candidate.
    pub lower_bound: Cost,
    /// Cached child lower bounds; the child node is the source of truth.
    pub cached_child_lower_bounds: Vec<Cost>,
    /// Cached child exact costs, filled as children become final.
    pub cached_child_costs: Vec<Option<Cost>>,
    pub status: CandidateStatus,
}

impl Candidate {
    pub fn new(member: MemberId, child_requests: Vec<Request>, lower_bound: Cost) -> Self {
        let child_count = child_requests.len();
        Self {
            member,
            child_requests,
            lower_bound,
            cached_child_lower_bounds: vec![Cost::ZERO; child_count],
            cached_child_costs: vec![None; child_count],
            status: CandidateStatus::Waiting,
        }
    }

    /// The exact cost, once every child is final.
    pub fn exact_cost(&self) -> Option<Cost> {
        match self.status {
            CandidateStatus::Costed { cost } => Some(cost),
            _ => None,
        }
    }

    pub fn is_waiting(&self) -> bool {
        self.status == CandidateStatus::Waiting
    }

    /// Tightest lower bound this candidate can contribute to its node.
    /// Once costed, the exact cost is known and is itself the candidate's
    /// contribution; before that, only the admissible lower bound exists.
    pub fn effective_lower_bound(&self) -> Cost {
        match self.status {
            CandidateStatus::Costed { cost } => cost,
            _ => self.lower_bound,
        }
    }
}

/// One `(group, request)` optimization.
#[derive(Debug, Clone)]
pub struct RequestNode {
    pub key: RequestKey,
    pub phase: GroupRequestPhase,
    /// Candidates in the order they should be considered.
    pub candidates: Vec<Candidate>,
    /// Index of the candidate with the cheapest exact cost so far.
    pub best_candidate: Option<usize>,
    /// Minimum admissible lower bound across live candidates.
    pub lower_bound: Option<Cost>,
    /// Candidates that are not finished yet.
    pub pending: usize,
    /// At least one candidate was skipped because of the incumbent.
    pub bound_pruned: bool,
}

impl RequestNode {
    pub fn new(key: RequestKey) -> Self {
        Self {
            key,
            phase: GroupRequestPhase::Open,
            candidates: Vec::new(),
            best_candidate: None,
            lower_bound: None,
            pending: 0,
            bound_pruned: false,
        }
    }

    /// Cost of the selected candidate, if one is already costed.
    pub fn best_cost(&self) -> Option<Cost> {
        self.best_candidate
            .and_then(|index| self.candidates[index].exact_cost())
    }

    /// Recompute the node lower bound from the live candidates.
    pub fn recompute_lower_bound(&mut self) {
        self.lower_bound = self
            .candidates
            .iter()
            .filter(|candidate| candidate.status != CandidateStatus::Dead)
            .map(Candidate::effective_lower_bound)
            .min();
    }

    /// Whether the current best is already proven optimal for this node.
    pub fn is_proven(&self) -> bool {
        self.best_cost()
            .zip(self.lower_bound)
            .is_some_and(|(best, lower_bound)| best == lower_bound)
    }
}

/// Per-run request/candidate state.
///
/// The root key is kept so root candidates can publish the incumbent.
/// Group phases live in the memo; this structure is scheduler-side only.
#[derive(Debug)]
pub struct Scheduler {
    root: RequestKey,
    nodes: HashMap<RequestKey, RequestNode>,
    visiting: HashSet<RequestKey>,
    incumbent: Option<Cost>,
}

impl Scheduler {
    pub fn new(root: RequestKey) -> Self {
        Self {
            root,
            nodes: HashMap::new(),
            visiting: HashSet::new(),
            incumbent: None,
        }
    }

    pub fn node(&self, key: RequestKey) -> Option<&RequestNode> {
        self.nodes.get(&key)
    }

    pub fn insert_node(&mut self, node: RequestNode) {
        self.nodes.insert(node.key, node);
    }

    /// Mark a request as being resolved; `false` means it is a cycle.
    pub fn begin(&mut self, key: RequestKey) -> bool {
        self.visiting.insert(key)
    }

    pub fn end(&mut self, key: RequestKey) {
        self.visiting.remove(&key);
    }

    pub fn is_root(&self, key: RequestKey) -> bool {
        key == self.root
    }

    pub fn incumbent(&self) -> Option<Cost> {
        self.incumbent
    }

    pub fn update_incumbent(&mut self, cost: Cost) {
        self.incumbent = Some(self.incumbent.map_or(cost, |current| current.min(cost)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> RequestKey {
        (GroupId::new(0), Request::default_request())
    }

    #[test]
    fn candidate_has_no_exact_cost_until_costed() {
        let mut candidate = Candidate::new(MemberId::new(0), Vec::new(), Cost::new(2));
        assert_eq!(candidate.exact_cost(), None);
        assert!(candidate.is_waiting());

        candidate.status = CandidateStatus::Costed { cost: Cost::new(4) };
        assert_eq!(candidate.exact_cost(), Some(Cost::new(4)));
        assert!(!candidate.is_waiting());
    }

    #[test]
    fn node_lower_bound_uses_exact_cost_of_costed_candidates() {
        let mut node = RequestNode::new(key());
        let mut first = Candidate::new(MemberId::new(0), Vec::new(), Cost::new(2));
        first.status = CandidateStatus::Costed { cost: Cost::new(4) };
        let second = Candidate::new(MemberId::new(1), Vec::new(), Cost::new(3));
        node.candidates = vec![first, second];
        node.best_candidate = Some(0);
        node.pending = 1;

        assert_eq!(node.best_cost(), Some(Cost::new(4)));
        node.recompute_lower_bound();
        assert_eq!(node.lower_bound, Some(Cost::new(3)));
        assert!(!node.is_proven());
    }

    #[test]
    fn node_lower_bound_ignores_dead_candidates() {
        let mut node = RequestNode::new(key());
        let mut first = Candidate::new(MemberId::new(0), Vec::new(), Cost::new(2));
        first.status = CandidateStatus::Dead;
        let second = Candidate::new(MemberId::new(1), Vec::new(), Cost::new(3));
        node.candidates = vec![first, second];
        node.recompute_lower_bound();

        assert_eq!(node.lower_bound, Some(Cost::new(3)));
    }
}

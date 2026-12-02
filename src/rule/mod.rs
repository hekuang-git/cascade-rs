//! Rules: the transformations that grow the memo.
//!
//! A rule sees one member and may insert transformed members into the
//! group that member belongs to (exploration) or insert physical twins
//! (implementation). Termination is not the rule's business: it comes
//! from the memo's dedup — a rule that keeps deriving the same member
//! keeps getting `MemberInsertion::Existing` back, and the Step-5
//! driver stops when a full pass inserts nothing.
//!
//! # The four rules
//!
//! Each rule is a unit struct implementing [`Rule`]:
//!
//! - `JoinCommute` — exploration. Matches an inner join and inserts the
//!   same join with its children swapped into the SAME group.
//!   commute∘commute dedups back to the original, so it is
//!   self-terminating. It also doubles as the hash-join build-side
//!   chooser: both child orders exist as alternatives, and the cost
//!   model decides.
//! - `TrivialImplementation` — implementation. Gives scan/filter/project
//!   their 1:1 physic twins so extraction never meets a group without a
//!   physic member.
//! - `JoinToHashJoin` — implementation. Inserts `Physic(HashJoin)` with
//!   the same children.
//! - `FilterPushdown` — exploration. Matches a filter whose child group
//!   contains a join member; classifies the filter's conjunct list and
//!   pushes each non-empty single-side subset below the join as one
//!   FilterOp. The rewritten join is an alternative in the FILTER's
//!   group — `Join(Filter(A,p),B)` is equivalent to
//!   `Filter(Join(A,B),p)`, but not to `Join(A,B)`, so it must not enter
//!   the join's group. Unpushed conjuncts become one FilterOp above the
//!   rewritten join; the original filter member is kept.
//!
//! A group's reachable tables are the union of `ScanOp::table` over all
//! members reachable through its logical members' children; a table on
//! both sides (self-join) makes every conjunct referencing it "mixed",
//! so it stays above.

use crate::error::OptimizerError;
use crate::id::MemberId;
use crate::memo::Memo;

pub mod exploration;
pub mod implementation;

pub use exploration::{FilterPushdown, JoinCommute};
pub use implementation::{JoinToHashJoin, TrivialImplementation};

/// Exploration vs implementation — the driver runs Exploration rules to
/// a fixpoint and Implementation rules once per member afterwards.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleKind {
    Exploration,
    Implementation,
}

/// One memo transformation: applicability check plus an insert.
pub trait Rule {
    fn name(&self) -> &'static str;
    fn kind(&self) -> RuleKind;
    /// Read-only applicability check.
    fn matches(&self, memo: &Memo, member: MemberId) -> bool;
    /// Apply to this member; Ok(true) = the memo actually grew.
    fn apply(&self, memo: &mut Memo, member: MemberId) -> Result<bool, OptimizerError>;
}

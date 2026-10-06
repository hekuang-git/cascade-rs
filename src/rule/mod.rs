//! Rules: the transformations that grow the memo.
//!
//! A rule sees one member and may insert transformed members into the
//! group that member belongs to (exploration) or insert physical twins
//! (implementation). Termination is not the rule's business: it comes
//! from the memo's dedup — a rule that keeps deriving the same member
//! keeps getting `MemberInsertion::Existing` back, and the Step-5
//! driver stops when a full pass inserts nothing.
//!
//! # TODO: Step 4 — implement the four rules per these contracts
//!
//! ```text
//! #[derive(Debug, Clone, Copy, PartialEq, Eq)]
//! pub enum RuleKind {
//!     /// logic→logic alternatives inside one group; run to fixpoint
//!     Exploration,
//!     /// logic→physical twins; run once per member
//!     Implementation,
//! }
//!
//! pub trait Rule {
//!     fn name(&self) -> &'static str;
//!     fn kind(&self) -> RuleKind;
//!     /// Read-only applicability check.
//!     fn matches(&self, memo: &Memo, member: MemberId) -> bool;
//!     /// Ok(true) = the memo actually grew.
//!     fn apply(&self, memo: &mut Memo, member: MemberId)
//!         -> Result<bool, OptimizerError>;
//! }
//! ```
//!
//! The four rules (each a unit struct implementing `Rule`):
//!
//! - `JoinCommute` — Exploration. matches: `Logic(Join{inner})`
//!   members. apply: insert the same join with children swapped into
//!   the same group. commute∘commute dedups back to the original —
//!   self-terminating. (Doubling as the hash-join build-side chooser:
//!   both child orders exist as alternatives, cost decides.)
//! - `FilterPushdown` — Exploration. matches: `Logic(Filter)` whose
//!   single child group contains a `Logic(Join)` member. apply: split
//!   the predicate into conjuncts (splitting on AND only); a conjunct
//!   whose referenced table set (the `table`s of the `Column`s inside
//!   it) is a NON-EMPTY subset of exactly one side's reachable scan
//!   tables is pushed down through
//!   [`Memo::insert_group`] as a filter group between the join and that
//!   side, and the join gains a second member pointing at the wrapper.
//!   Mixed or empty conjuncts stay above. The original filter member is
//!   kept — memo alternatives coexist.
//! - `JoinToHashJoin` — Implementation. matches: `Logic(Join)` members.
//!   apply: insert `Physical(HashJoin)` with the same children.
//! - `TrivialImplementation` — Implementation. matches: `Logic`
//!   Scan/Filter/Project. apply: insert the 1:1 physical twin (SeqScan /
//!   Filter / Project) so extraction never meets a group without a
//!   physical member.
//!
//! Side-table note for `FilterPushdown`: a group's reachable scan
//! tables are the union of `ScanOp::table` over ALL members reachable
//! through its logical members' children. A table appearing on both
//! sides (self-join) makes every conjunct referencing it "mixed" — it
//! stays above.
//!
//! Placeholder stubs below, to be replaced.

use crate::error::OptimizerError;
use crate::id::MemberId;
use crate::memo::Memo;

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

// TODO: the four rules — see the contracts above.

/// TODO: swap the children of an inner join.
pub struct JoinCommute;

/// TODO: push single-side filter conjuncts below a join.
pub struct FilterPushdown;

/// TODO: logic join → physical hash join.
pub struct JoinToHashJoin;

/// TODO: 1:1 physical twins for scan/filter/project.
pub struct TrivialImplementation;

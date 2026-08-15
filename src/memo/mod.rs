//! Memo: the Cascades structure holding the whole search space.
//!
//! A two-level arena:
//!
//! - [`Group`] — one equivalence class: expressions that are logically
//!   interchangeable.
//! - [`Member`] — one member of a group: an operator payload plus child
//!   *groups* (not child expressions — that indirection is what makes
//!   the memo compact, and what lets one rewrite benefit every context
//!   above it). Named after db3's `Group::Member`; the Cascades
//!   literature calls the same concept a *group expression*.
//!
//! Unlike db3, which nests `members_` inside each `Group`, members here
//! live in their own arena with a [`Member::group`] backpointer — that
//! is what lets Step 7 lock groups and members independently.
//!
//! Storage follows the arena rule: plain `Vec`s indexed by
//! `GroupId`/`MemberId` — the Rust translation of db3's PMR memo pools,
//! minus pointers and lifetimes. This step is single-threaded (`&self`
//! readers, `&mut self` mutators); the Step-7 concurrent version swaps
//! the internals to `Vec<RwLock<_>>` + atomic id allocation, and readers
//! written against `&Group` keep working via `Deref` on the read guard.
//!
//! # Deduplication
//!
//! Before a member is inserted, `(fingerprint, children)` is looked up
//! in a `HashMap`; a hit returns the existing id and does NOT add a
//! second member to the group. The fingerprint is the canonical
//! JSON string of the operator (see [`canonical_fingerprint`]) —
//! `Operator` contains `Expr` trees whose `Literal` arm holds
//! `serde_json::Value`, which has no `Hash` impl (floats), so the
//! serialized form is hashed instead.
//!
//! # TODO: Step 2 — implement per this contract
//!
//! ```text
//! pub struct Group {
//!     id: GroupId,                // == index in the groups arena
//!     members: Vec<MemberId>,     // members, in insertion order
//! }
//!
//! pub struct Member {
//!     id: MemberId,               // == index in the members arena
//!     group: GroupId,             // owning group (backpointer)
//!     operator: Operator,         // Logic or Physical payload
//!     children: Vec<GroupId>,     // child groups, left to right
//! }
//!
//! pub struct Memo {
//!     groups: Vec<Group>,
//!     members: Vec<Member>,
//!     dedup: HashMap<(String, Vec<GroupId>), MemberId>,
//! }
//!
//! impl Memo {
//!     pub fn new() -> Self;
//!
//!     /// Deep insert (db3: `DeepEnqueLogic` with `target == nullptr`).
//!     /// Binds a whole plan subtree bottom-up: every child subtree
//!     /// becomes — or dedup-reuses — its group, and groups are only
//!     /// ever born holding their first member. Returns the root group.
//!     pub fn add_plan(&mut self, plan: &PlanNode<Operator>)
//!         -> Result<GroupId, OptimizerError>;
//!
//!     /// Targeted insert (db3: `DeepEnqueLogic` with `target != nullptr`)
//!     /// — the path rules use: put `operator` with already-bound
//!     /// `children` into the EXISTING `group`. Dedup on
//!     /// (fingerprint, children): a hit returns the existing id and no
//!     /// second member is added. Fails with OptimizerError::Memo when
//!     /// `group` or any child id is out of bounds — dangling ids are
//!     /// memo corruption, reported, not silently tolerated; and a
//!     /// failed call must not leave anything half-inserted (validate
//!     /// *before* mutating).
//!     pub fn add_member(
//!         &mut self,
//!         group: GroupId,
//!         operator: Operator,
//!         children: Vec<GroupId>,
//!     ) -> Result<MemberId, OptimizerError>;
//!
//!     /// Index-style accessors: a bad id is a caller bug, same contract
//!     /// as slicing a Vec out of bounds (panic, not Option/Result).
//!     pub fn group(&self, id: GroupId) -> &Group;
//!     pub fn group_mut(&mut self, id: GroupId) -> &mut Group;
//!     pub fn member(&self, id: MemberId) -> &Member;
//!     pub fn member_mut(&mut self, id: MemberId) -> &mut Member;
//! }
//! ```
//!
//! Notes:
//! - There is deliberately NO `add_group()`. In db3 a group is only ever
//!   born inside `TryInsertGroup`, holding its first member — an empty
//!   group is an invariant violation (extraction would have nothing to
//!   pick). Groups come into existence through `add_plan`, or already
//!   exist when a rule calls `add_member`.
//! - `add_plan` takes `&PlanNode<Operator>` — the unified-operator tree
//!   form; import `PlanNode` from `crate::plan` when implementing it.
//!   Step 3's binder feeds it the parsed JSON plan.
//! - Public fields, no getters — internal data structure; accessor
//!   methods would be ceremony. (Step 7 revisits visibility when fields
//!   move behind locks.)
//! - The `id` field duplicates the arena index on purpose: backpointers
//!   stay cheap and Debug output stays readable.
//! - Derive `Debug` (+ `Clone` where it comes free) per the coding rules.
//! - Expect the borrow checker here: the dedup lookup wants `&self` while
//!   the method holds `&mut self`. Sequence the borrows — build the key,
//!   look up (read borrow ends), then mutate. NLL makes the straightforward
//!   order compile.
//! - Placeholder stubs below, to be replaced.

use std::collections::HashMap;

use crate::error::OptimizerError;
use crate::id::{GroupId, MemberId};
use crate::plan::Operator;

/// Canonical fingerprint of an operator: its JSON form with a
/// deterministic key order.
///
/// Two-step canonicalization: serialize to `serde_json::Value` first —
/// its object type is a `BTreeMap`, so keys come out sorted regardless
/// of struct field order — then serialize that to a string. Two
/// operators get equal strings iff they are structurally equal. The
/// result is an owned `String` so it can be a plain HashMap key.
///
/// Both conversions are infallible for derived serde impls.
pub fn canonical_fingerprint(operator: &Operator) -> String {
    serde_json::to_string(&serde_json::to_value(operator).expect("operator serializes"))
        .expect("Value serializes")
}

/// TODO: the memo arena — see the contract above.
#[derive(Debug)]
pub struct Memo {}

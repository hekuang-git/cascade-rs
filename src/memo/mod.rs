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
//! Before a member is inserted, its [`MemoKey`] — the operator's
//! canonical JSON (the node alone, children nowhere in the string) plus
//! the child group ids — is looked up in the dedup map; a hit returns
//! the existing id and does NOT add a second member to the group. The
//! fingerprint half is a JSON string because `Operator` contains `Expr`
//! trees whose `Literal` arm holds `serde_json::Value`, which has no
//! `Hash` impl (floats), so the serialized form is keyed instead.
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
//!     dedup: HashMap<MemoKey, MemberId>,
//! }
//!
//! /// Dedup identity: the node's fingerprint string (children appear
//! /// nowhere in it) plus the children, as ids only.
//! #[derive(Debug, Clone, PartialEq, Eq, Hash)]
//! pub struct MemoKey { fingerprint: String, children: Vec<GroupId> }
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
//!     /// (fingerprint, children): a hit returns Existing (no second
//!     /// member is added), a miss Inserted — rules need the distinction
//!     /// as their termination signal. Fails with OptimizerError::Memo
//!     /// when `group` or any child id is out of bounds — dangling ids
//!     /// are memo corruption, reported, not silently tolerated; and a
//!     /// failed call must not leave anything half-inserted (validate
//!     /// *before* mutating).
//!     pub fn add_member(
//!         &mut self,
//!         group: GroupId,
//!         operator: Operator,
//!         children: Vec<GroupId>,
//!     ) -> Result<MemberInsertion, OptimizerError>;
//!
//!     /// Group-wrapper insert (db3: `TryInsertGroup`): rules create
//!     /// intermediate groups, e.g. a pushed-down filter sitting between
//!     /// a join and its input. Dedup on (fingerprint, children): a hit
//!     /// returns the group of the existing member (no duplicate
//!     /// wrapper), a miss births a new group holding this member.
//!     pub fn insert_group(
//!         &mut self,
//!         operator: Operator,
//!         children: Vec<GroupId>,
//!     ) -> Result<(GroupId, MemberInsertion), OptimizerError>;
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
//!   Step 3's register feeds it the parsed JSON plan.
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

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::catalog::Catalog;
use crate::error::OptimizerError;
use crate::id::{GroupId, MemberId};
use crate::plan::{LogicOp, Operator, PlanNode};
use crate::table::{TableId, TableRegistry, TableSet};

mod group;
mod member;

pub use group::Group;
pub use member::Member;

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

/// The dedup identity of a memo member: the operator's canonical JSON
/// (the node alone — children appear nowhere in the string) plus the
/// child groups, which enter ONLY as ids. db3's `MemoKeyHash` /
/// `MemoKeyEqual` pair as one typed key.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct MemoKey {
    fingerprint: String,
    children: Vec<GroupId>,
}

impl MemoKey {
    pub fn new(operator: &Operator, children: &[GroupId]) -> Self {
        Self {
            fingerprint: canonical_fingerprint(operator),
            children: children.to_vec(),
        }
    }
}

/// The outcome of [`Memo::add_member`]: dedup may have found the member
/// already present. Rules read the distinction as their termination
/// signal — only an [`MemberInsertion::Inserted`] means the memo grew.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemberInsertion {
    /// The key was already in the dedup map; no second member was added.
    Existing(MemberId),
    /// A new member was allocated and linked into the group.
    Inserted(MemberId),
}

impl MemberInsertion {
    /// The member id, whichever way it came to be.
    pub fn id(self) -> MemberId {
        match self {
            MemberInsertion::Existing(id) | MemberInsertion::Inserted(id) => id,
        }
    }

    /// True iff this call actually grew the memo.
    pub fn is_new(self) -> bool {
        matches!(self, MemberInsertion::Inserted(_))
    }
}

/// The memo arena: equivalence groups, their members, the dedup index
/// that keeps structurally identical members singletons, and a
/// read-only handle to the query's [`Catalog`].
#[derive(Debug)]
pub struct Memo {
    groups: Vec<Group>,
    members: Vec<Member>,
    dedup: HashMap<MemoKey, MemberId>,
    catalog: Arc<Catalog>,
}

impl Memo {
    /// A memo over `catalog`. The catalog must already contain every
    /// relation key the plans to be registered will mention — build it
    /// with [`Catalog::from_plan`] (or `intern_plan`) first.
    pub fn new(catalog: Arc<Catalog>) -> Self {
        Memo {
            groups: Vec::new(),
            members: Vec::new(),
            dedup: HashMap::new(),
            catalog,
        }
    }

    pub fn group(&self, id: GroupId) -> &Group {
        &self.groups[id.index()]
    }

    pub fn group_mut(&mut self, id: GroupId) -> &mut Group {
        &mut self.groups[id.index()]
    }

    pub fn member(&self, id: MemberId) -> &Member {
        &self.members[id.index()]
    }

    pub fn member_mut(&mut self, id: MemberId) -> &mut Member {
        &mut self.members[id.index()]
    }

    /// Number of groups currently in the memo — handy for budget
    /// assertions in tests ("binding this plan must not grow the memo").
    pub fn group_count(&self) -> usize {
        self.groups.len()
    }

    /// The query's catalog.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The catalog's relation-key interner.
    pub fn tables(&self) -> &TableRegistry {
        self.catalog.tables()
    }

    /// The dense id of `key`, if the catalog has interned it.
    pub fn table_id(&self, key: &str) -> Option<TableId> {
        self.catalog.id_of(key)
    }

    /// The set of tables the logical members under `group` can produce:
    /// the union of every `Scan` reachable through their children.
    ///
    /// Computed on demand and cycle-safe; a group whose members add a
    /// new scan later naturally reports a bigger set next time.
    pub fn tables_of(&self, group: GroupId) -> TableSet {
        let mut visited = HashSet::new();
        let mut out = TableSet::new();
        self.collect_tables(group, &mut visited, &mut out);
        out
    }

    fn collect_tables(&self, group: GroupId, visited: &mut HashSet<GroupId>, out: &mut TableSet) {
        if !visited.insert(group) {
            return;
        }
        for &member in &self.group(group).members {
            let m = self.member(member);
            if let Operator::Logic(LogicOp::Scan(scan)) = &m.operator
                && let Some(id) = self.catalog.id_of(&scan.table)
            {
                out.insert(id);
            }
            for &child in &m.children {
                self.collect_tables(child, visited, out);
            }
        }
    }

    pub fn add_plan(&mut self, plan: &PlanNode<Operator>) -> Result<GroupId, OptimizerError> {
        let child_groups = plan
            .children
            .iter()
            .map(|child| self.add_plan(child))
            .collect::<Result<Vec<_>, _>>()?;

        let key = MemoKey::new(&plan.op, &child_groups);
        if let Some(&member_id) = self.dedup.get(&key) {
            return Ok(self.member(member_id).group);
        }

        let group_id = GroupId::new(self.groups.len() as u32);
        self.groups.push(Group {
            id: group_id,
            members: Vec::new(),
        });
        self.add_member(group_id, plan.op.clone(), child_groups)?;

        Ok(group_id)
    }

    pub fn add_member(
        &mut self,
        group_id: GroupId,
        operator: Operator,
        children: Vec<GroupId>,
    ) -> Result<MemberInsertion, OptimizerError> {
        if group_id.index() >= self.groups.len() {
            return Err(OptimizerError::Memo(format!(
                "GroupId {} out of bounds",
                group_id
            )));
        }
        children.iter().try_for_each(|&child_id| {
            if child_id.index() >= self.groups.len() {
                return Err(OptimizerError::Memo(format!(
                    "Child GroupId {} out of bounds",
                    child_id
                )));
            }
            Ok(())
        })?;

        let key = MemoKey::new(&operator, &children);
        if let Some(&member_id) = self.dedup.get(&key) {
            return Ok(MemberInsertion::Existing(member_id));
        }

        let member_id = self.members.len();
        self.members.push(Member {
            id: MemberId::new(member_id as u32),
            group: group_id,
            operator,
            children: children.clone(),
        });
        self.group_mut(group_id)
            .members
            .push(MemberId::new(member_id as u32));
        self.dedup.insert(key, MemberId::new(member_id as u32));
        Ok(MemberInsertion::Inserted(MemberId::new(member_id as u32)))
    }

    /// TODO: group-wrapper insert — see the contract above.
    pub fn insert_group(
        &mut self,
        operator: Operator,
        children: Vec<GroupId>,
    ) -> Result<(GroupId, MemberInsertion), OptimizerError> {
        todo!("group-wrapper insert")
    }
}

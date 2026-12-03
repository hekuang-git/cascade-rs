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
//! # Layout
//!
//! `Group { id, members }` and `Member { id, group, operator, children }`
//! live in separate arenas; the backpointer plus the group's member list
//! give both directions. Three insert paths:
//!
//! - [`Memo::add_plan`] — deep bind (db3 `DeepEnqueLogic`, target NULL):
//!   children resolve bottom-up, then the node dedups or births a group.
//! - [`Memo::add_member`] — targeted insert (db3 target != NULL): the
//!   path rules use; returns [`MemberInsertion`] so callers know whether
//!   the memo grew.
//! - [`Memo::insert_group`] — wrapper birth (db3 `TryInsertGroup`): rules
//!   that need an intermediate group (a pushed-down filter between a
//!   join and its input).
//!
//! There is deliberately no `add_group()`: a group is only ever born
//! holding its first member. An empty group is an invariant violation —
//! extraction would have nothing to pick.
//!
//! # Table identity
//!
//! Scan names are relation keys, not bare table names (see
//! `ScanOp::table`). [`Memo::intern_table`] maps them to dense
//! [`TableId`]s; [`Memo::tables_of`] answers "which tables can this
//! group produce?" as a [`TableSet`], computed on demand by walking the
//! logical members' children.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::context::PlanContext;
use crate::error::OptimizerError;
use crate::id::{ExprId, GroupId, MemberId, TableId};
use crate::meta::Catalog;
use crate::plan::{LogicOp, PhysicOp, PlanNode};
use crate::pools::{TableRegistry, TableSet};
use crate::property::Request;

mod group;
mod member;
mod operator;

pub use group::{Best, Group};
pub use member::Member;
pub use operator::Operator;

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
/// read-only handle to the query's [`PlanContext`].
#[derive(Debug)]
pub struct Memo {
    groups: Vec<Group>,
    members: Vec<Member>,
    dedup: HashMap<MemoKey, MemberId>,
    ctx: Arc<PlanContext>,
}

impl Memo {
    /// A memo over `ctx`. The context must already contain every
    /// relation key and expression id the plans to be registered will
    /// mention — build it with [`PlanContext::from_json_plan`].
    pub fn new(ctx: Arc<PlanContext>) -> Self {
        Memo {
            groups: Vec::new(),
            members: Vec::new(),
            dedup: HashMap::new(),
            ctx,
        }
    }

    /// The query's side tables.
    pub fn ctx(&self) -> &PlanContext {
        &self.ctx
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

    /// The best physic member for `request`, if the cost pass has run.
    pub fn best(&self, group: GroupId, request: Request) -> Option<Best> {
        self.group(group).best.get(&request).copied()
    }

    /// Record `best` for `request` in `group`.
    pub fn set_best(&mut self, group: GroupId, request: Request, best: Best) {
        self.group_mut(group).best.insert(request, best);
    }

    /// Clear every group's best table, before a fresh cost pass.
    pub fn clear_best(&mut self) {
        for group in &mut self.groups {
            group.best.clear();
        }
    }

    /// Preorder traversal of the group graph reachable from `root`:
    /// the group first, then the children of every member, each group
    /// visited once even when shared (a memo is a DAG, not a tree).
    pub fn visit_groups(&self, root: GroupId, f: &mut impl FnMut(GroupId, &Group)) {
        let mut visited = HashSet::new();
        self.visit_groups_inner(root, &mut visited, f);
    }

    fn visit_groups_inner(
        &self,
        group: GroupId,
        visited: &mut HashSet<GroupId>,
        f: &mut impl FnMut(GroupId, &Group),
    ) {
        if !visited.insert(group) {
            return;
        }
        let g = self.group(group);
        f(group, g);
        for &member in &g.members {
            for &child in &self.member(member).children {
                self.visit_groups_inner(child, visited, f);
            }
        }
    }

    /// The query's catalog.
    pub fn catalog(&self) -> &Catalog {
        self.ctx.catalog()
    }

    /// The catalog's relation-key interner.
    pub fn tables(&self) -> &TableRegistry {
        self.ctx.catalog().tables()
    }

    /// The dense id of `key`, if the catalog has interned it.
    pub fn table_id(&self, key: &str) -> Option<TableId> {
        self.ctx.catalog().id_of(key)
    }

    /// The query's expression pool.
    pub fn exprs(&self) -> &crate::pools::ExprPool {
        self.ctx.exprs()
    }

    /// The expression behind `id`.
    pub fn expr(&self, id: ExprId) -> &crate::plan::Expr {
        self.ctx.expr(id)
    }

    /// Render an expression with relation names, for debugging.
    pub fn render_expr(&self, id: ExprId) -> String {
        self.exprs().render(id, self.tables())
    }

    /// A human-readable dump of every group and member, with predicates
    /// resolved through the pool. Useful in assertion messages.
    pub fn dump(&self) -> String {
        let mut out = String::new();
        for (index, group) in self.groups.iter().enumerate() {
            out.push_str(&format!("G{index}:\n"));
            for &member_id in &group.members {
                let member = self.member(member_id);
                let children: Vec<String> =
                    member.children.iter().map(ToString::to_string).collect();
                out.push_str(&format!(
                    "  M{}: {}  children=[{}]\n",
                    member_id.raw(),
                    self.describe_operator(&member.operator),
                    children.join(", ")
                ));
            }
        }
        out
    }

    fn render_conjuncts(&self, conjuncts: &[ExprId]) -> String {
        if conjuncts.is_empty() {
            return "true".to_string();
        }
        conjuncts
            .iter()
            .map(|&id| self.render_expr(id))
            .collect::<Vec<_>>()
            .join(" AND ")
    }

    fn describe_operator(&self, operator: &Operator) -> String {
        match operator {
            Operator::Logic(LogicOp::Scan(scan)) => {
                format!("scan({})", self.tables().name(scan.table).unwrap_or("?"))
            }
            Operator::Logic(LogicOp::Filter(filter)) => {
                format!("filter({})", self.render_conjuncts(&filter.conjuncts))
            }
            Operator::Logic(LogicOp::Project(project)) => format!(
                "project[{}]",
                project
                    .outputs
                    .iter()
                    .map(|&id| self.render_expr(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            Operator::Logic(LogicOp::Join(join)) => format!(
                "join({:?}, {})",
                join.join_type,
                self.render_conjuncts(&join.conjuncts)
            ),
            Operator::Physic(PhysicOp::SeqScan { table }) => {
                format!("seq_scan({})", self.tables().name(*table).unwrap_or("?"))
            }
            Operator::Physic(PhysicOp::Filter { conjuncts }) => {
                format!("physic_filter({})", self.render_conjuncts(conjuncts))
            }
            Operator::Physic(PhysicOp::HashJoin {
                join_type,
                conjuncts,
            }) => format!(
                "hash_join({:?}, {})",
                join_type,
                self.render_conjuncts(conjuncts)
            ),
            Operator::Physic(PhysicOp::NestedLoopJoin {
                join_type,
                conjuncts,
            }) => format!(
                "nested_loop_join({:?}, {})",
                join_type,
                self.render_conjuncts(conjuncts)
            ),
            Operator::Physic(PhysicOp::Project { outputs }) => format!(
                "physic_project[{}]",
                outputs
                    .iter()
                    .map(|&id| self.render_expr(id))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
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
            if let Operator::Logic(LogicOp::Scan(scan)) = &m.operator {
                out.insert(scan.table);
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
            best: HashMap::new(),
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
        self.validate_children(&children)?;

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

    /// Insert `logic_op` as the first member of a new group, deduplicated
    /// against existing expressions: a hit returns the member's existing
    /// group, a miss births a group holding this member. Rules use this
    /// to create wrapper groups (a pushed-down filter between a join and
    /// its input).
    ///
    /// The returned group is NOT attached to anything: it becomes
    /// reachable only when a member references it through `children`.
    /// Callers that create intermediate groups must link them before
    /// returning; the memo has no garbage collector, so an unlinked
    /// group is simply never visited.
    pub fn insert_group(
        &mut self,
        logic_op: LogicOp,
        children: Vec<GroupId>,
    ) -> Result<(GroupId, MemberInsertion), OptimizerError> {
        self.validate_children(&children)?;

        let operator = Operator::Logic(logic_op);
        let key = MemoKey::new(&operator, &children);
        if let Some(&member_id) = self.dedup.get(&key) {
            let group_id = self.member(member_id).group;
            return Ok((group_id, MemberInsertion::Existing(member_id)));
        }

        // Allocate the member and the group together: a group is born
        // holding its first member, never empty, and a failed child
        // validation above leaves no state behind.
        let group_id = GroupId::new(self.groups.len() as u32);
        let member_id = self.append_member(group_id, operator, children);
        self.groups.push(Group {
            id: group_id,
            members: vec![member_id],
            best: HashMap::new(),
        });
        self.dedup.insert(key, member_id);
        Ok((group_id, MemberInsertion::Inserted(member_id)))
    }

    /// Allocate a member and append it to the members arena. The caller
    /// decides which group it belongs to and when to link it.
    fn append_member(
        &mut self,
        group_id: GroupId,
        operator: Operator,
        children: Vec<GroupId>,
    ) -> MemberId {
        let member_id = MemberId::new(self.members.len() as u32);
        self.members.push(Member {
            id: member_id,
            group: group_id,
            operator,
            children,
        });
        member_id
    }

    fn validate_children(&self, children: &[GroupId]) -> Result<(), OptimizerError> {
        children.iter().try_for_each(|&child_id| {
            if child_id.index() >= self.groups.len() {
                return Err(OptimizerError::Memo(format!(
                    "Child GroupId {} out of bounds",
                    child_id
                )));
            }
            Ok(())
        })
    }
}

//! Step 2 acceptance tests: Memo arena, the two insert paths, and dedup.
//!
//! Expressions are ids: the memo never resolves them (that is the
//! pool's job during lowering), so these tests use a stand-in id where
//! only the operator's *shape* matters.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::id::{ExprId, GroupId};
use cascades_rs::memo::Operator;
use cascades_rs::memo::{Memo, MemoKey, canonical_fingerprint};
use cascades_rs::plan::{JoinType, LogicOp, PhysicOp, PlanNode};
use cascades_rs::pools::ExprPool;

fn new_memo() -> Memo {
    Memo::new(Arc::new(PlanContext::new(
        common::catalog().clone(),
        ExprPool::new(),
    )))
}

/// A predicate id the memo treats opaquely.
fn pred() -> ExprId {
    ExprId::new(0)
}

fn scan_node(table: &str) -> PlanNode<Operator> {
    PlanNode::leaf(Operator::logic(LogicOp::scan(common::tid(table))))
}

fn join_node(left: PlanNode<Operator>, right: PlanNode<Operator>) -> PlanNode<Operator> {
    PlanNode::new(
        Operator::logic(LogicOp::join(JoinType::Inner, vec![pred()])),
        vec![left, right],
    )
}

fn scan_op(table: &str) -> Operator {
    Operator::logic(LogicOp::scan(common::tid(table)))
}

fn seq_scan_op(table: &str) -> Operator {
    Operator::physic(PhysicOp::seq_scan(common::tid(table)))
}

fn join_op() -> Operator {
    Operator::logic(LogicOp::join(JoinType::Inner, vec![pred()]))
}

#[test]
fn deep_insert_creates_groups_bottom_up() {
    let mut memo = new_memo();
    let root = memo
        .add_plan(&join_node(scan_node("t1"), scan_node("t2")))
        .unwrap();

    // three groups: join root + two scan leaves
    assert_eq!(memo.group(root).members.len(), 1);
    let children = memo.member(memo.group(root).members[0]).children.clone();
    assert_eq!(children.len(), 2);
    for child in &children {
        assert_eq!(memo.group(*child).members.len(), 1);
    }
}

#[test]
fn deep_insert_reuses_existing_child_groups() {
    let mut memo = new_memo();
    let t1 = memo.add_plan(&scan_node("t1")).unwrap();

    // a join over (t1, t2) must find the ALREADY-BOUND t1 group
    let root = memo
        .add_plan(&join_node(scan_node("t1"), scan_node("t2")))
        .unwrap();
    let children = memo.member(memo.group(root).members[0]).children.clone();

    assert_eq!(children[0], t1, "cascading dedup must reuse the t1 group");
    assert_ne!(children[1], t1);
}

#[test]
fn deep_insert_dedups_identical_plans() {
    let mut memo = new_memo();
    let a = memo.add_plan(&scan_node("t1")).unwrap();
    let b = memo.add_plan(&scan_node("t1")).unwrap();

    assert_eq!(a, b);
    assert_eq!(memo.group(a).members.len(), 1);
}

#[test]
fn member_links_back_to_its_group() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t1")).unwrap();
    let m = memo.group(g).members[0];

    assert_eq!(memo.member(m).group, g);
    assert_eq!(memo.member(m).operator, scan_op("t1"));
    assert!(memo.member(m).children.is_empty());
}

#[test]
fn add_member_lands_in_the_specified_group() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t9")).unwrap();
    let gl = memo.add_plan(&scan_node("t1")).unwrap();
    let gr = memo.add_plan(&scan_node("t2")).unwrap();

    assert_eq!(memo.group(g).members.len(), 1);
    let m = memo.add_member(g, join_op(), vec![gl, gr]).unwrap().id();
    assert_eq!(memo.member(m).group, g);
    assert_eq!(memo.member(m).children, vec![gl, gr]);
    // the group now holds its original scan plus the rule-added join
    assert_eq!(memo.group(g).members.len(), 2);
}

#[test]
fn identical_operator_and_children_dedup() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t0")).unwrap();

    let a = memo.add_member(g, scan_op("t1"), vec![]).unwrap().id();
    let b = memo.add_member(g, scan_op("t1"), vec![]).unwrap().id();

    assert_eq!(a, b);
    assert_eq!(memo.group(g).members.len(), 2);
}

#[test]
fn dedup_is_sensitive_to_children() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t0")).unwrap();
    let c0 = memo.add_plan(&scan_node("t1")).unwrap();
    let c1 = memo.add_plan(&scan_node("t2")).unwrap();

    let a = memo.add_member(g, join_op(), vec![c0, c1]).unwrap().id();
    let b = memo.add_member(g, join_op(), vec![c1, c0]).unwrap().id();

    // same operator, different child order: distinct members
    assert_ne!(a, b);
    assert_eq!(memo.group(g).members.len(), 3);
}

#[test]
fn dedup_is_sensitive_to_operator() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t0")).unwrap();

    let a = memo.add_member(g, scan_op("t1"), vec![]).unwrap().id();
    let b = memo.add_member(g, scan_op("t2"), vec![]).unwrap().id();
    assert_ne!(a, b);

    // logical vs physical arm of the unified enum: never dedups
    let c = memo.add_member(g, seq_scan_op("t1"), vec![]).unwrap().id();
    assert_ne!(a, c);
    assert_eq!(memo.group(g).members.len(), 4);
}

#[test]
fn dedup_is_sensitive_to_predicate() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t0")).unwrap();

    let mk = |pred: ExprId| Operator::logic(LogicOp::filter(vec![pred]));
    let a = memo.add_member(g, mk(ExprId::new(1)), vec![]).unwrap().id();
    let b = memo.add_member(g, mk(ExprId::new(2)), vec![]).unwrap().id();

    assert_ne!(a, b);
    assert_eq!(memo.group(g).members.len(), 3);
}

#[test]
fn fingerprint_is_canonical_string() {
    assert_eq!(
        canonical_fingerprint(&scan_op("t1")),
        canonical_fingerprint(&scan_op("t1"))
    );
    assert_ne!(
        canonical_fingerprint(&scan_op("t1")),
        canonical_fingerprint(&scan_op("t2"))
    );
    assert_ne!(
        canonical_fingerprint(&scan_op("t1")),
        canonical_fingerprint(&seq_scan_op("t1"))
    );
    // it is a JSON string — stable AND readable in debug dumps
    assert!(canonical_fingerprint(&scan_op("t1")).contains(r#""scan""#));
}

#[test]
fn dangling_ids_are_rejected() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t1")).unwrap();

    // unknown target group
    assert!(
        memo.add_member(GroupId::new(42), scan_op("t"), vec![])
            .is_err()
    );

    // unknown child group
    let bad = memo.add_member(g, join_op(), vec![g, GroupId::new(7)]);
    assert!(bad.is_err());

    // a failed insertion must not leave a half-added member behind
    assert_eq!(memo.group(g).members.len(), 1);
}

#[test]
fn mutators_allow_in_place_updates() {
    let mut memo = new_memo();
    let g = memo.add_plan(&scan_node("t1")).unwrap();
    let m = memo.group(g).members[0];

    memo.member_mut(m).operator = scan_op("t9");
    assert_eq!(memo.member(m).operator, scan_op("t9"));

    memo.group_mut(g).members.clear();
    assert!(memo.group(g).members.is_empty());
}

#[test]
fn memo_key_identity_binds_node_and_children() {
    let g3 = GroupId::new(3);
    let g7 = GroupId::new(7);

    // same node, same children -> same key
    assert_eq!(
        MemoKey::new(&scan_op("t1"), &[g3]),
        MemoKey::new(&scan_op("t1"), &[g3])
    );
    // children enter the identity: same node, different ids -> different key
    assert_ne!(
        MemoKey::new(&scan_op("t1"), &[g3]),
        MemoKey::new(&scan_op("t1"), &[g7])
    );
    // node enters the identity: different node, same children -> different key
    assert_ne!(
        MemoKey::new(&scan_op("t1"), &[g3]),
        MemoKey::new(&scan_op("t2"), &[g3])
    );
}

#[test]
fn insert_group_with_dangling_child_leaves_no_group() {
    let mut memo = new_memo();
    let before = memo.group_count();

    let result = memo.insert_group(
        LogicOp::filter(vec![ExprId::new(0)]),
        vec![GroupId::new(42)],
    );

    assert!(result.is_err());
    assert_eq!(
        memo.group_count(),
        before,
        "a failed insert must not leave a half-built group"
    );
}

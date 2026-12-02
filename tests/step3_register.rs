//! Step 3 acceptance tests: register (arity validation + memo binding).
//!
//! Plans are bound (expressions are ids); the memo never resolves them,
//! so a stand-in predicate id is enough here.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::error::OptimizerError;
use cascades_rs::id::ExprId;
use cascades_rs::input::{register, validate};
use cascades_rs::memo::Memo;
use cascades_rs::plan::{JoinType, LogicOp, PlanNode};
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

fn scan(table: &str) -> PlanNode<LogicOp> {
    PlanNode::scan(common::tid(table))
}

fn filter(child: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode::filter(child, vec![pred()])
}

fn project(child: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode::project(child, vec![ExprId::new(1)])
}

fn join(left: PlanNode<LogicOp>, right: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode::join(left, right, JoinType::Inner, vec![pred()])
}

#[test]
fn validate_accepts_a_well_formed_tree() {
    let plan = join(filter(scan("t1")), scan("t2"));
    validate(&plan).unwrap();
}

#[test]
fn validate_rejects_scan_with_children() {
    let plan = PlanNode::new(LogicOp::scan(common::tid("t1")), vec![scan("t2")]);
    assert!(matches!(
        validate(&plan),
        Err(OptimizerError::InvalidPlan(_))
    ));
}

#[test]
fn validate_rejects_join_with_one_child() {
    let plan = join(scan("t1"), scan("t2"));
    let one_child = PlanNode::new(plan.op, vec![scan("t1")]);
    assert!(matches!(
        validate(&one_child),
        Err(OptimizerError::InvalidPlan(_))
    ));
}

#[test]
fn validate_rejects_filter_with_two_children() {
    let two_children = filter(scan("t1"));
    let PlanNode { op, .. } = two_children;
    let bad = PlanNode::new(op, vec![scan("t1"), scan("t2")]);
    assert!(matches!(
        validate(&bad),
        Err(OptimizerError::InvalidPlan(_))
    ));
}

#[test]
fn validate_rejects_project_without_child() {
    let plan = PlanNode::new(LogicOp::project(vec![ExprId::new(1)]), vec![]);
    assert!(matches!(
        validate(&plan),
        Err(OptimizerError::InvalidPlan(_))
    ));
}

#[test]
fn register_registers_a_join_plan_bottom_up() {
    let mut memo = new_memo();
    let plan = join(filter(scan("t1")), scan("t2"));
    let root = register(&plan, &mut memo).unwrap();

    // join + filter + two scans = 4 groups
    assert_eq!(memo.group_count(), 4);
    let root_children = memo.member(memo.group(root).members[0]).children.clone();
    assert_eq!(root_children.len(), 2);

    // first child is the filter group, whose only child is the t1 scan
    let filter_group = root_children[0];
    let filter_children = memo
        .member(memo.group(filter_group).members[0])
        .children
        .clone();
    assert_eq!(filter_children.len(), 1);
    assert_eq!(memo.group(filter_children[0]).members.len(), 1);
}

#[test]
fn register_is_deduplicated_across_calls() {
    let mut memo = new_memo();
    let plan = join(filter(scan("t1")), scan("t2"));

    let first = register(&plan, &mut memo).unwrap();
    let second = register(&plan, &mut memo).unwrap();

    assert_eq!(first, second);
    assert_eq!(
        memo.group_count(),
        4,
        "re-registering must not grow the memo"
    );
}

#[test]
fn register_shares_subtrees_across_different_plans() {
    let mut memo = new_memo();
    let a = register(&join(scan("t1"), scan("t2")), &mut memo).unwrap();
    let b = register(&join(scan("t1"), scan("t3")), &mut memo).unwrap();

    // the t1 scan group is shared by both join roots
    let a_children = memo.member(memo.group(a).members[0]).children.clone();
    let b_children = memo.member(memo.group(b).members[0]).children.clone();
    assert_eq!(a_children[0], b_children[0]);
    assert_ne!(a_children[1], b_children[1]);
    assert_eq!(memo.group_count(), 5); // 2 joins + t1 + t2 + t3
}

#[test]
fn register_accepts_project_over_scan() {
    let mut memo = new_memo();
    let root = register(&project(scan("t1")), &mut memo).unwrap();

    assert_eq!(memo.group_count(), 2);
    let children = memo.member(memo.group(root).members[0]).children.clone();
    assert_eq!(children.len(), 1);
}

#[test]
fn register_failure_leaves_memo_untouched() {
    let mut memo = new_memo();

    // seed the memo with one valid plan
    let good = register(&scan("t1"), &mut memo).unwrap();
    assert_eq!(memo.group_count(), 1);

    // a broken join (one child) must fail WITHOUT mutating the memo
    let broken = join(scan("t2"), scan("t3"));
    let PlanNode { op, .. } = broken;
    let bad = PlanNode::new(op, vec![scan("t2")]);
    assert!(register(&bad, &mut memo).is_err());
    assert_eq!(memo.group_count(), 1);

    // the memo still works: re-registering the good plan dedups to the root
    assert_eq!(register(&scan("t1"), &mut memo).unwrap(), good);
}

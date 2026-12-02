//! Traversal infrastructure: preorder visits over the three tree-ish
//! structures.
//!
//! - `PlanNode<Op>` is a real tree (owned children).
//! - `ExprPool` is a DAG (expression ids, shared subexpressions).
//! - `Memo` is a graph of groups (shared groups, possible cycles).
//!
//! Each test pins the order and the "visit once" semantics.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::id::{ExprId, GroupId};
use cascades_rs::input::register;
use cascades_rs::memo::{Memo, Operator};
use cascades_rs::plan::{
    Expr, JoinType, JsonExpr, JsonFilterOp, JsonJoinOp, JsonLogicOp, JsonScanOp, LiteralExpr,
    LogicOp, PlanNode,
};
use cascades_rs::pools::ExprPool;

#[derive(Debug, PartialEq, Eq)]
enum Label {
    Join,
    Filter,
    Scan,
    Project,
}

// --- JSON plan trees -------------------------------------------------------

fn json_literal() -> JsonExpr {
    JsonExpr::Literal(LiteralExpr { value: 1.into() })
}

fn json_scan(table: &str) -> PlanNode<JsonLogicOp> {
    PlanNode::new(
        JsonLogicOp::Scan(JsonScanOp {
            table: table.into(),
        }),
        vec![],
    )
}

fn json_filter(child: PlanNode<JsonLogicOp>) -> PlanNode<JsonLogicOp> {
    PlanNode::new(
        JsonLogicOp::Filter(JsonFilterOp {
            predicate: json_literal(),
        }),
        vec![child],
    )
}

fn json_join(left: PlanNode<JsonLogicOp>, right: PlanNode<JsonLogicOp>) -> PlanNode<JsonLogicOp> {
    PlanNode::new(
        JsonLogicOp::Join(JsonJoinOp {
            join_type: JoinType::Inner,
            predicate: json_literal(),
        }),
        vec![left, right],
    )
}

fn json_labels(plan: &PlanNode<JsonLogicOp>) -> Vec<Label> {
    let mut labels = Vec::new();
    plan.visit(&mut |node| match &node.op {
        JsonLogicOp::Join(_) => labels.push(Label::Join),
        JsonLogicOp::Filter(_) => labels.push(Label::Filter),
        JsonLogicOp::Scan(_) => labels.push(Label::Scan),
        JsonLogicOp::Project(_) => labels.push(Label::Project),
    });
    labels
}

#[test]
fn plan_visit_is_preorder_over_all_nodes() {
    let plan = json_join(json_filter(json_scan("t1")), json_scan("t2"));
    assert_eq!(
        json_labels(&plan),
        vec![Label::Join, Label::Filter, Label::Scan, Label::Scan]
    );
}

#[test]
fn plan_visit_on_a_leaf_visits_once() {
    let plan = json_scan("t1");
    assert_eq!(json_labels(&plan), vec![Label::Scan]);
}

// --- bound plan trees (the container is generic) ---------------------------

fn scan(table: &str) -> PlanNode<LogicOp> {
    PlanNode::scan(common::tid(table))
}

#[test]
fn plan_visit_works_for_bound_trees_too() {
    let plan = PlanNode::join(
        scan("t1"),
        scan("t2"),
        JoinType::Inner,
        vec![ExprId::new(0)],
    );

    let mut count = 0;
    let mut first = None;
    plan.visit(&mut |node| {
        if first.is_none() {
            first = Some(match &node.op {
                LogicOp::Join(_) => Label::Join,
                LogicOp::Filter(_) => Label::Filter,
                LogicOp::Scan(_) => Label::Scan,
                LogicOp::Project(_) => Label::Project,
            });
        }
        count += 1;
    });

    assert_eq!(count, 3);
    assert_eq!(first, Some(Label::Join));
}

// --- expression DAG --------------------------------------------------------

#[test]
fn expr_visit_is_preorder_and_visits_shared_nodes_once() {
    let mut pool = ExprPool::new();
    let a = pool.intern(Expr::column(common::tid("t1"), "a"));
    let b = pool.intern(Expr::column(common::tid("t1"), "b"));
    let inner = pool.intern(Expr::and(a, b));
    // a appears twice below `outer`: shared subexpressions must not be
    // expanded into two visits.
    let outer = pool.intern(Expr::and(inner, a));

    let mut visited = Vec::new();
    pool.visit(outer, &mut |id, _| visited.push(id));

    assert_eq!(visited, vec![outer, inner, a, b]);
}

#[test]
fn expr_visit_on_a_leaf_visits_once() {
    let mut pool = ExprPool::new();
    let a = pool.intern(Expr::column(common::tid("t1"), "a"));

    let mut visited = Vec::new();
    pool.visit(a, &mut |id, _| visited.push(id));
    assert_eq!(visited, vec![a]);
}

// --- memo group graph ------------------------------------------------------

fn registered(plan: &PlanNode<LogicOp>) -> (Memo, GroupId) {
    let ctx = PlanContext::new(common::catalog().clone(), ExprPool::new());
    let mut memo = Memo::new(Arc::new(ctx));
    let root = register(plan, &mut memo).unwrap();
    (memo, root)
}

fn group_label(memo: &Memo, group: GroupId) -> Label {
    let member = memo.group(group).members[0];
    match &memo.member(member).operator {
        Operator::Logic(LogicOp::Join(_)) => Label::Join,
        Operator::Logic(LogicOp::Filter(_)) => Label::Filter,
        Operator::Logic(LogicOp::Scan(_)) => Label::Scan,
        Operator::Logic(LogicOp::Project(_)) => Label::Project,
        Operator::Physic(_) => panic!("no physic members expected here"),
    }
}

#[test]
fn memo_visit_groups_is_preorder_over_the_group_graph() {
    let plan = PlanNode::join(
        PlanNode::filter(scan("t1"), vec![ExprId::new(1)]),
        scan("t2"),
        JoinType::Inner,
        vec![ExprId::new(0)],
    );
    let (memo, root) = registered(&plan);

    let mut labels = Vec::new();
    memo.visit_groups(root, &mut |group, _| {
        labels.push(group_label(&memo, group));
    });

    assert_eq!(
        labels,
        vec![Label::Join, Label::Filter, Label::Scan, Label::Scan]
    );
}

#[test]
fn memo_visit_groups_visits_a_shared_child_once() {
    // Self-join on one relation: both children resolve to the same
    // group, so the graph has two groups, not three.
    let plan = PlanNode::join(
        scan("t1"),
        scan("t1"),
        JoinType::Inner,
        vec![ExprId::new(0)],
    );
    let (memo, root) = registered(&plan);

    let mut visited = Vec::new();
    memo.visit_groups(root, &mut |group, _| visited.push(group));

    assert_eq!(visited.len(), 2);
    assert_eq!(visited[0], root);
    assert_eq!(visited.iter().filter(|&&g| g == visited[1]).count(), 1);
}

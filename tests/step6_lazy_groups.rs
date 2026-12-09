//! Step 6: lazy per-group exploration and implementation.

mod common;

use std::sync::Arc;

use cascades_rs::cascade::{Optimizer, Request, TrivialCostModel};
use cascades_rs::context::PlanContext;
use cascades_rs::id::GroupId;
use cascades_rs::input::register;
use cascades_rs::memo::{GroupPhase, Memo};
use cascades_rs::plan::{Expr, JoinType, LogicOp, Operator, PlanNode};
use cascades_rs::pools::ExprPool;
use cascades_rs::rule::{FilterPushdown, JoinCommute, JoinToHashJoin, Rule, TrivialImplementation};

fn optimizer() -> Optimizer<TrivialCostModel> {
    let rules: Vec<Box<dyn Rule>> = vec![
        Box::new(JoinCommute),
        Box::new(FilterPushdown),
        Box::new(JoinToHashJoin),
        Box::new(TrivialImplementation),
    ];
    Optimizer::new(rules, TrivialCostModel)
}

/// `Filter(left_pred, Join(Scan t1, Scan t2))`, so pushdown can rewrite
/// both the original and the commuted join.
fn setup() -> (Memo, GroupId) {
    let mut pool = ExprPool::new();
    let (t1, t2) = (common::tid("t1"), common::tid("t2"));

    let t1_id = pool.intern(Expr::column(t1, "id"));
    let t2_fk = pool.intern(Expr::column(t2, "t1_id"));
    let join_pred = pool.intern(Expr::eq(t1_id, t2_fk));
    let age = pool.intern(Expr::column(t1, "age"));
    let five = pool.intern(Expr::literal(5));
    let left_pred = pool.intern(Expr::eq(age, five));

    let plan = PlanNode::filter(
        PlanNode::join(
            PlanNode::scan(t1),
            PlanNode::scan(t2),
            JoinType::Inner,
            vec![join_pred],
        ),
        vec![left_pred],
    );

    let ctx = PlanContext::new(common::catalog().clone(), pool);
    let mut memo = Memo::new(Arc::new(ctx));
    let root = register(&plan, &mut memo).unwrap();
    (memo, root)
}

fn groups_from(memo: &Memo, root: GroupId) -> Vec<GroupId> {
    let mut groups = Vec::new();
    memo.visit_groups(root, &mut |group, _| groups.push(group));
    groups
}

#[test]
fn groups_start_unexplored() {
    let (memo, _root) = setup();

    for index in 0..memo.group_count() {
        let group = memo.group(GroupId::new(index as u32));
        assert_eq!(group.phase, GroupPhase::Unexplored);
    }
}

#[test]
fn optimize_marks_reachable_groups_implemented() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let groups = groups_from(&memo, root);
    assert!(!groups.is_empty());
    for group in groups {
        assert_eq!(
            memo.group(group).phase,
            GroupPhase::Implemented,
            "reachable group {group} must be brought to Implemented"
        );
    }
}

#[test]
fn exploration_sees_child_alternatives_before_parent_rules() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    // FilterPushdown reads the join alternatives in its child group. If
    // the child was explored first, it sees both the original and the
    // commuted join and adds one pushed alternative for each.
    let logic_joins = memo
        .group(root)
        .members
        .iter()
        .filter(|&&member| {
            matches!(
                memo.member(member).operator,
                Operator::Logic(LogicOp::Join(_))
            )
        })
        .count();
    assert!(
        logic_joins >= 2,
        "pushdown must see both join orders, found {logic_joins} pushed join(s); memo:\n{}",
        cascades_rs::render::dump(&memo)
    );
}

#[test]
fn cost_still_selects_the_cheaper_member() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let best = memo.best(root, Request::default_request()).unwrap();
    assert!(matches!(
        memo.member(best.member).operator,
        Operator::Physic(_)
    ));
    assert!(best.cost.raw() > 0);
}

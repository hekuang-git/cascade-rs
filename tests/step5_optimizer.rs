//! Step 5 acceptance tests: the single-threaded optimizer driver.
//!
//! Ignored until `Optimizer::optimize` is implemented; remove the
//! `#[ignore]` attributes to turn them into the red spec.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::cost::TrivialCostModel;
use cascades_rs::id::GroupId;
use cascades_rs::input::register;
use cascades_rs::memo::{Best, Memo, Operator};
use cascades_rs::optimizer::Optimizer;
use cascades_rs::plan::{Expr, JoinType, LogicOp, PhysicOp, PlanNode};
use cascades_rs::pools::ExprPool;
use cascades_rs::property::Request;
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

/// `Filter(Join(Scan t1, Scan t2))` with real predicates in the pool, so
/// the pushdown rule can classify them.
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

fn total_members(memo: &Memo) -> usize {
    (0..memo.group_count())
        .map(|index| memo.group(GroupId::new(index as u32)).members.len())
        .sum()
}

fn groups_from(memo: &Memo, root: GroupId) -> Vec<GroupId> {
    let mut groups = Vec::new();
    memo.visit_groups(root, &mut |group, _| groups.push(group));
    groups
}

#[test]
#[ignore = "step 5: driver not implemented"]
fn optimize_implements_and_costs_every_group() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let groups = groups_from(&memo, root);
    assert!(!groups.is_empty());
    for group in groups {
        let best = memo
            .best(group, Request::default_request())
            .unwrap_or_else(|| panic!("no best member for {group}"));
        assert!(
            matches!(memo.member(best.member).operator, Operator::Physic(_)),
            "best member of {group} must be physic"
        );
        assert!(best.cost.raw() > 0, "cost must be positive");
    }
}

#[test]
#[ignore = "step 5: driver not implemented"]
fn optimize_adds_exploration_alternatives() {
    let (mut memo, root) = setup();
    let before = total_members(&memo);

    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    assert!(
        total_members(&memo) > before,
        "exploration/implementation must add members"
    );

    // the join group has the original join plus the commute mirror
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_members = memo
        .group(join_group)
        .members
        .iter()
        .filter(|&&member| {
            matches!(
                memo.member(member).operator,
                Operator::Logic(LogicOp::Join(_))
            )
        })
        .count();
    assert!(join_members >= 2, "expected at least two join alternatives");
}

#[test]
#[ignore = "step 5: driver not implemented"]
fn optimize_is_idempotent() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();

    opt.optimize(&mut memo, root).unwrap();
    let count = total_members(&memo);
    let groups = groups_from(&memo, root);
    let bests: Vec<Option<Best>> = groups
        .iter()
        .map(|&group| memo.best(group, Request::default_request()))
        .collect();

    opt.optimize(&mut memo, root).unwrap();

    assert_eq!(total_members(&memo), count, "second pass must not grow");
    for (group, before) in groups.iter().zip(bests) {
        assert_eq!(
            memo.best(*group, Request::default_request()),
            before,
            "best member must not change on a second pass"
        );
    }
}

#[test]
#[ignore = "step 5: driver not implemented"]
fn best_prefers_cheaper_physic_member() {
    let (mut memo, root) = setup();

    // Add a nested-loop twin by hand; the implementation rule will add a
    // hash join. With TrivialCostModel (2 vs 3) the hash join must win.
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_member = memo
        .group(join_group)
        .members
        .iter()
        .copied()
        .find(|&member| {
            matches!(
                memo.member(member).operator,
                Operator::Logic(LogicOp::Join(_))
            )
        })
        .expect("join member");
    let (children, join_op) = {
        let member = memo.member(join_member);
        (
            member.children.clone(),
            member.operator.as_logic().unwrap().clone(),
        )
    };
    let LogicOp::Join(join) = join_op else {
        unreachable!()
    };
    memo.add_member(
        join_group,
        Operator::physic(PhysicOp::nested_loop_join(
            join.join_type,
            join.conjuncts.clone(),
        )),
        children,
    )
    .unwrap();

    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let best = memo.best(join_group, Request::default_request()).unwrap();
    assert!(
        matches!(
            memo.member(best.member).operator,
            Operator::Physic(PhysicOp::HashJoin { .. })
        ),
        "the cheaper hash join must be the best member"
    );
}

#[test]
#[ignore = "step 5: driver not implemented"]
fn optimize_without_rules_still_costs() {
    // No rules: the memo already contains logic members only, so there is
    // no physic member to cost. The driver must terminate without a best.
    let (mut memo, root) = setup();
    let rules: Vec<Box<dyn Rule>> = Vec::new();
    let mut opt = Optimizer::new(rules, TrivialCostModel);
    opt.optimize(&mut memo, root).unwrap();

    assert!(memo.best(root, Request::default_request()).is_none());
}

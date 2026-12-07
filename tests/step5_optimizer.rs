//! Step 5 acceptance tests: the single-threaded optimizer driver.
//!
//! Exploration, implementation and the request/cost infrastructure are
//! covered here; the cost/best tests stay ignored until the cost pass is
//! implemented.

mod common;

use std::sync::Arc;

use cascades_rs::cascade::{
    Cost, CostModel, Optimizer, PhysicalProperties, Request, TrivialCostModel,
};
use cascades_rs::context::PlanContext;
use cascades_rs::id::{ExprId, GroupId};
use cascades_rs::input::register;
use cascades_rs::memo::{Best, Memo, Operator};
use cascades_rs::plan::{Expr, JoinType, LogicOp, PhysicOp, PlanNode};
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

fn has_physic_member(memo: &Memo) -> bool {
    (0..memo.group_count()).any(|index| {
        memo.group(GroupId::new(index as u32))
            .members
            .iter()
            .any(|&member| matches!(memo.member(member).operator, Operator::Physic(_)))
    })
}

// --- infrastructure -------------------------------------------------------

#[test]
fn default_request_is_satisfied() {
    assert!(PhysicalProperties.satisfies(Request::default_request()));
}

#[test]
fn trivial_cost_model_weights_operators() {
    let model = TrivialCostModel;
    let conjunct = ExprId::new(0);
    let one = Cost::new(1);

    assert_eq!(model.cost(&PhysicOp::seq_scan(common::tid("t1")), &[]), one);
    assert_eq!(
        model.cost(&PhysicOp::filter(vec![conjunct]), &[one]),
        Cost::new(2)
    );
    assert_eq!(
        model.cost(
            &PhysicOp::hash_join(JoinType::Inner, vec![conjunct]),
            &[one, one]
        ),
        Cost::new(4)
    );
    assert_eq!(
        model.cost(
            &PhysicOp::nested_loop_join(JoinType::Inner, vec![conjunct]),
            &[one, one]
        ),
        Cost::new(5)
    );
}

#[test]
fn memo_best_table_roundtrip() {
    let (mut memo, root) = setup();
    let request = Request::default_request();
    assert!(memo.best(root, request).is_none());

    let member = memo.group(root).members[0];
    let best = Best {
        member,
        cost: Cost::new(7),
    };
    memo.set_best(root, request, best);
    assert_eq!(memo.best(root, request), Some(best));

    memo.clear_best();
    assert!(memo.best(root, request).is_none());
}

// --- driver: exploration and implementation -------------------------------

#[test]
fn optimizer_explores_and_implements_members() {
    let (mut memo, root) = setup();
    let before = total_members(&memo);

    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    assert!(
        total_members(&memo) > before,
        "exploration/implementation must add members"
    );

    // the join group has the original join, the commute mirror, and the
    // hash-join twin
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];
    let mut logic_joins = 0;
    let mut hash_joins = 0;
    for &member in &memo.group(join_group).members {
        match &memo.member(member).operator {
            Operator::Logic(LogicOp::Join(_)) => logic_joins += 1,
            Operator::Physic(PhysicOp::HashJoin { .. }) => hash_joins += 1,
            _ => {}
        }
    }
    assert!(logic_joins >= 2, "commute must add a join alternative");
    assert!(
        hash_joins >= 2,
        "each join alternative gets its own hash-join twin"
    );
}

#[test]
fn optimizer_member_counts_are_idempotent() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();

    opt.optimize(&mut memo, root).unwrap();
    let count = total_members(&memo);
    opt.optimize(&mut memo, root).unwrap();

    assert_eq!(total_members(&memo), count, "second pass must not grow");
}

#[test]
fn exploration_only_rules_add_no_physic_members() {
    let (mut memo, root) = setup();
    let before = total_members(&memo);
    let rules: Vec<Box<dyn Rule>> = vec![Box::new(JoinCommute), Box::new(FilterPushdown)];
    let mut opt = Optimizer::new(rules, TrivialCostModel);

    opt.optimize(&mut memo, root).unwrap();

    assert!(total_members(&memo) > before);
    assert!(!has_physic_member(&memo));
}

#[test]
fn optimize_without_rules_terminates() {
    let (mut memo, root) = setup();
    let rules: Vec<Box<dyn Rule>> = Vec::new();
    let mut opt = Optimizer::new(rules, TrivialCostModel);

    opt.optimize(&mut memo, root).unwrap();
    assert!(memo.best(root, Request::default_request()).is_none());
}

// --- driver: cost pass (pending) ------------------------------------------

#[test]
#[ignore = "step 5: cost pass not implemented"]
fn optimize_costs_every_group() {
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
#[ignore = "step 5: cost pass not implemented"]
fn optimize_costs_children_first() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let request = Request::default_request();
    for group in groups_from(&memo, root) {
        let best = memo.best(group, request).expect("best member");
        for &child in &memo.member(best.member).children {
            assert!(
                memo.best(child, request).is_some(),
                "child {child} must be costed before its parent"
            );
        }
    }
}

#[test]
#[ignore = "step 5: cost pass not implemented"]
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
fn child_requests_follow_operator_arity() {
    let request = Request::default_request();
    let conjunct = ExprId::new(0);

    assert!(
        PhysicOp::seq_scan(common::tid("t1"))
            .child_requests(request)
            .is_empty()
    );

    for op in [
        PhysicOp::filter(vec![conjunct]),
        PhysicOp::project(vec![conjunct]),
    ] {
        assert_eq!(op.child_requests(request), vec![request]);
    }

    for op in [
        PhysicOp::hash_join(JoinType::Inner, vec![conjunct]),
        PhysicOp::nested_loop_join(JoinType::Inner, vec![conjunct]),
    ] {
        assert_eq!(op.child_requests(request), vec![request, request]);
    }
}

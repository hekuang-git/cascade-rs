//! Step 6: request/candidate state and lower-bound pruning.

mod common;

use std::sync::Arc;

use cascades_rs::cascade::{
    CandidateStatus, GroupRequestPhase, Optimizer, Request, TrivialCostModel,
};
use cascades_rs::context::PlanContext;
use cascades_rs::id::GroupId;
use cascades_rs::input::register;
use cascades_rs::memo::Memo;
use cascades_rs::plan::{Expr, JoinType, LogicOp, Operator, PhysicOp, PlanNode};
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

fn join_group(memo: &Memo, root: GroupId) -> GroupId {
    let filter_member = memo.group(root).members[0];
    memo.member(filter_member).children[0]
}

#[test]
fn scheduler_records_final_nodes_and_candidates() {
    let (mut memo, root) = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let scheduler = opt.scheduler().expect("scheduler state");
    let node = scheduler
        .node((root, Request::default_request()))
        .expect("root request node");

    assert_eq!(node.phase, GroupRequestPhase::Final);
    assert!(!node.candidates.is_empty());
    assert!(node.best_candidate.is_some());
    assert!(node.best_cost().is_some());
    assert!(node.lower_bound.is_some());
    assert!(node.lower_bound.unwrap() <= node.best_cost().unwrap());
    assert_eq!(node.pending, 0);
    assert!(scheduler.incumbent().is_some());
    assert_eq!(scheduler.incumbent(), node.best_cost());
}

#[test]
fn candidate_lower_bound_prunes_dominated_member() {
    let (mut memo, root) = setup();
    let join = join_group(&memo, root);

    // Add a nested-loop twin by hand; the implementation rule adds hash
    // joins. With TrivialCostModel the hash join wins, and the NLJ's
    // lower bound reaches the best cost before its children are all
    // costed.
    let join_member = memo
        .group(join)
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
    let (children, operator) = {
        let member = memo.member(join_member);
        (
            member.children.clone(),
            member.operator.as_logic().unwrap().clone(),
        )
    };
    let LogicOp::Join(join_op) = operator else {
        unreachable!()
    };
    memo.add_member(
        join,
        Operator::physic(PhysicOp::nested_loop_join(
            join_op.join_type,
            join_op.conjuncts.clone(),
        )),
        children,
    )
    .unwrap();

    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let scheduler = opt.scheduler().expect("scheduler state");
    let node = scheduler
        .node((join, Request::default_request()))
        .expect("join request node");

    let nested_loop = node
        .candidates
        .iter()
        .find(|candidate| {
            matches!(
                memo.member(candidate.member).operator,
                Operator::Physic(PhysicOp::NestedLoopJoin { .. })
            )
        })
        .expect("nested-loop candidate");

    assert_eq!(nested_loop.status, CandidateStatus::PrunedByBest);
    assert_eq!(nested_loop.exact_cost(), None);

    let best = node.best_cost().expect("best cost");
    assert!(matches!(
        memo.member(node.candidates[node.best_candidate.unwrap()].member)
            .operator,
        Operator::Physic(PhysicOp::HashJoin { .. })
    ));
    assert_eq!(node.lower_bound, Some(best));
    assert!(node.is_proven());
}

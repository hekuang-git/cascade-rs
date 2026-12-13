//! Step 6: the group phase is forward-only.
//!
//! Once exploration closes a group, its logic set is final: a new logic
//! member is rejected instead of rolling the group back. Physic members
//! can still be appended after implementation, which is where enforcers
//! for different requests will land.

mod common;

use std::sync::Arc;

use cascades_rs::cascade::{Optimizer, Request, TrivialCostModel};
use cascades_rs::context::PlanContext;
use cascades_rs::error::OptimizerError;
use cascades_rs::id::{ExprId, GroupId, MemberId};
use cascades_rs::input::register;
use cascades_rs::memo::{GroupPhase, MemberInsertion, Memo};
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

struct Fixture {
    memo: Memo,
    root: GroupId,
    join_group: GroupId,
    /// `t2.t1_id = 7`, not used by the initial plan.
    extra_pred: ExprId,
}

fn setup() -> Fixture {
    let mut pool = ExprPool::new();
    let (t1, t2) = (common::tid("t1"), common::tid("t2"));

    let t1_id = pool.intern(Expr::column(t1, "id"));
    let t2_fk = pool.intern(Expr::column(t2, "t1_id"));
    let join_pred = pool.intern(Expr::eq(t1_id, t2_fk));
    let age = pool.intern(Expr::column(t1, "age"));
    let five = pool.intern(Expr::literal(5));
    let left_pred = pool.intern(Expr::eq(age, five));
    let seven = pool.intern(Expr::literal(7));
    let extra_pred = pool.intern(Expr::eq(t2_fk, seven));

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
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];

    Fixture {
        memo,
        root,
        join_group,
        extra_pred,
    }
}

fn first_logic_join(memo: &Memo, group: GroupId) -> MemberId {
    memo.group(group)
        .members
        .iter()
        .copied()
        .find(|&member| {
            matches!(
                memo.member(member).operator,
                Operator::Logic(LogicOp::Join(_))
            )
        })
        .expect("a logic join member")
}

#[test]
fn logic_member_after_exploration_is_rejected() {
    let Fixture {
        mut memo,
        root,
        join_group,
        extra_pred,
    } = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let phase_before = memo.group(join_group).phase;
    assert_eq!(phase_before, GroupPhase::Implemented);
    let best_before = memo.best(join_group, Request::default_request());
    assert!(best_before.is_some());

    let join_member = first_logic_join(&memo, join_group);
    let children = memo.member(join_member).children.clone();
    let error = memo
        .add_member(
            join_group,
            Operator::logic(LogicOp::join(JoinType::Inner, vec![extra_pred])),
            children,
        )
        .expect_err("a logic member after exploration must be rejected");

    assert!(
        matches!(error, OptimizerError::InvalidMember(_)),
        "unexpected error: {error}"
    );
    assert_eq!(memo.group(join_group).phase, phase_before);
    assert_eq!(
        memo.best(join_group, Request::default_request()),
        best_before
    );
}

#[test]
fn duplicate_logic_member_after_exploration_is_a_no_op() {
    let Fixture {
        mut memo,
        root,
        join_group,
        ..
    } = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let join_member = first_logic_join(&memo, join_group);
    let (operator, children) = {
        let member = memo.member(join_member);
        (member.operator.clone(), member.children.clone())
    };

    let insertion = memo.add_member(join_group, operator, children).unwrap();
    assert!(matches!(insertion, MemberInsertion::Existing(_)));
    assert_eq!(memo.group(join_group).phase, GroupPhase::Implemented);
}

#[test]
fn physic_member_after_implementation_is_allowed() {
    let Fixture {
        mut memo,
        root,
        join_group,
        ..
    } = setup();
    let mut opt = optimizer();
    opt.optimize(&mut memo, root).unwrap();

    let best_before = memo
        .best(join_group, Request::default_request())
        .expect("join group costed");
    let phase_before = memo.group(join_group).phase;

    let join_member = first_logic_join(&memo, join_group);
    let (children, operator) = {
        let member = memo.member(join_member);
        (
            member.children.clone(),
            member.operator.as_logic().unwrap().clone(),
        )
    };
    let LogicOp::Join(join) = operator else {
        unreachable!()
    };

    let insertion = memo
        .add_member(
            join_group,
            Operator::physic(PhysicOp::nested_loop_join(
                join.join_type,
                join.conjuncts.clone(),
            )),
            children,
        )
        .expect("physic members remain appendable");
    assert!(matches!(insertion, MemberInsertion::Inserted(_)));

    assert_eq!(memo.group(join_group).phase, phase_before);
    assert_eq!(
        memo.best(join_group, Request::default_request()),
        Some(best_before),
        "appending a physic member must not roll the phase or the best back"
    );
}

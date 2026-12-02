//! Step 4 acceptance tests: the four rules.
//!
//! Expressions are ids; the rules only ever copy or compare those ids,
//! so stand-ins are enough except where a test asserts on payload
//! equality.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::id::ExprId;
use cascades_rs::input::register;
use cascades_rs::memo::Memo;
use cascades_rs::memo::Operator;
use cascades_rs::plan::{Expr, JoinType, LogicOp, PhysicOp, PlanNode};
use cascades_rs::pools::ExprPool;
use cascades_rs::rule::{FilterPushdown, JoinCommute, JoinToHashJoin, Rule, TrivialImplementation};

/// Predicate id used by joins in these tests.
const JOIN_PRED: ExprId = ExprId::new(0);

fn new_memo() -> Memo {
    Memo::new(Arc::new(PlanContext::empty()))
}

fn memo_for(_plan: &PlanNode<LogicOp>) -> Memo {
    Memo::new(Arc::new(PlanContext::new(
        common::catalog().clone(),
        ExprPool::new(),
    )))
}

fn memo_with(pool: ExprPool) -> Memo {
    Memo::new(Arc::new(PlanContext::new(common::catalog().clone(), pool)))
}

/// Real predicates for the pushdown tests: a join condition, a left-only
/// conjunct, a mixed conjunct, and a conjunction with one conjunct per side.
struct Preds {
    join: ExprId,
    left: ExprId,
    mixed: ExprId,
    both_left: ExprId,
    both_right: ExprId,
}

fn preds(pool: &mut ExprPool) -> Preds {
    let (t1, t2) = (common::tid("t1"), common::tid("t2"));

    let t1_id = pool.intern(Expr::column(t1, "id"));
    let t2_fk = pool.intern(Expr::column(t2, "t1_id"));
    let join = pool.intern(Expr::eq(t1_id, t2_fk));

    let t1_age = pool.intern(Expr::column(t1, "age"));
    let five = pool.intern(Expr::literal(5));
    let left = pool.intern(Expr::eq(t1_age, five));

    let t1_a = pool.intern(Expr::column(t1, "a"));
    let t2_b = pool.intern(Expr::column(t2, "b"));
    let mixed = pool.intern(Expr::eq(t1_a, t2_b));

    let t1_a2 = pool.intern(Expr::column(t1, "a"));
    let five2 = pool.intern(Expr::literal(5));
    let both_left = pool.intern(Expr::eq(t1_a2, five2));
    let t2_b2 = pool.intern(Expr::column(t2, "b"));
    let seven = pool.intern(Expr::literal(7));
    let both_right = pool.intern(Expr::eq(t2_b2, seven));
    Preds {
        join,
        left,
        mixed,
        both_left,
        both_right,
    }
}

fn join_with(
    left: PlanNode<LogicOp>,
    right: PlanNode<LogicOp>,
    predicate: ExprId,
) -> PlanNode<LogicOp> {
    PlanNode::join(left, right, JoinType::Inner, vec![predicate])
}

fn scan(table: &str) -> PlanNode<LogicOp> {
    PlanNode::scan(common::tid(table))
}

fn join(left: PlanNode<LogicOp>, right: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    join_with(left, right, JOIN_PRED)
}

fn filter_over(child: PlanNode<LogicOp>, conjuncts: Vec<ExprId>) -> PlanNode<LogicOp> {
    PlanNode::filter(child, conjuncts)
}

fn project_over(child: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode::project(child, vec![ExprId::new(1)])
}

#[test]
fn join_commute_adds_the_mirror_member() {
    let plan = join(scan("t1"), scan("t2"));
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let join_member = memo.group(root).members[0];
    let rule = JoinCommute;

    assert!(rule.matches(&memo, join_member));
    assert!(rule.apply(&mut memo, join_member).unwrap());

    // mirror lives in the SAME group — that is what exploration means
    assert_eq!(memo.group(root).members.len(), 2);
    let mirror = memo.group(root).members[1];
    assert_eq!(memo.member(mirror).group, root);
    let orig = memo.member(join_member).children.clone();
    assert_eq!(memo.member(mirror).children, vec![orig[1], orig[0]]);
    assert_eq!(
        memo.member(mirror).operator,
        memo.member(join_member).operator
    );

    // commute∘commute dedups back to the original — self-terminating
    assert!(!rule.apply(&mut memo, join_member).unwrap());
    assert_eq!(memo.group(root).members.len(), 2);
}

#[test]
fn join_commute_matches_only_join_members() {
    let plan = join(scan("t1"), scan("t2"));
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let join_member = memo.group(root).members[0];
    let scan_member = memo.group(memo.member(join_member).children[0]).members[0];
    let rule = JoinCommute;

    assert!(rule.matches(&memo, join_member));
    assert!(!rule.matches(&memo, scan_member));
}

#[test]
fn filter_pushdown_pushes_single_side_conjunct() {
    let mut pool = ExprPool::new();
    let p = preds(&mut pool);
    let plan = filter_over(join_with(scan("t1"), scan("t2"), p.join), vec![p.left]);
    let mut memo = memo_with(pool);
    let filter_group = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(filter_group).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_children = memo
        .member(memo.group(join_group).members[0])
        .children
        .clone();
    let (left, right) = (join_children[0], join_children[1]);
    let rule = FilterPushdown;

    assert!(rule.matches(&memo, filter_member));
    assert!(rule.apply(&mut memo, filter_member).unwrap());

    // filter(join(A,B)) == join(filter(A), B): the pushed join is an
    // ALTERNATIVE in the filter's own group, not a member of the join group
    assert_eq!(memo.group(filter_group).members.len(), 2);
    let pushed = memo.group(filter_group).members[1];
    assert!(matches!(
        &memo.member(pushed).operator,
        Operator::Logic(LogicOp::Join(_))
    ));
    let pushed_children = memo.member(pushed).children.clone();
    assert_eq!(pushed_children[1], right);
    let wrapper = pushed_children[0];
    assert_ne!(wrapper, left, "the pushed filter gets a NEW group");
    assert_eq!(memo.group(wrapper).members.len(), 1);
    let wrapper_member = memo.group(wrapper).members[0];
    assert_eq!(
        memo.member(wrapper_member).operator,
        Operator::logic(LogicOp::filter(vec![p.left]))
    );
    assert_eq!(memo.member(wrapper_member).children, vec![left]);

    // untouched: join group, both sides
    assert_eq!(memo.group(join_group).members.len(), 1);
    assert_eq!(memo.group(right).members.len(), 1);
    assert_eq!(memo.group(left).members.len(), 1);

    // idempotent: wrappers and the pushed member both dedup
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
    assert_eq!(memo.group(filter_group).members.len(), 2);
}

#[test]
#[ignore = "residual conjunct pushdown is not implemented yet"]
fn filter_pushdown_pushes_partial_and_keeps_unpushed_above() {
    let mut pool = ExprPool::new();
    let p = preds(&mut pool);
    let plan = filter_over(
        join_with(scan("t1"), scan("t2"), p.join),
        vec![p.left, p.mixed],
    );
    let mut memo = memo_with(pool);
    let filter_group = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(filter_group).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_children = memo
        .member(memo.group(join_group).members[0])
        .children
        .clone();
    let (left, right) = (join_children[0], join_children[1]);
    let rule = FilterPushdown;

    assert!(rule.apply(&mut memo, filter_member).unwrap());

    // The pushed alternative is a FILTER carrying the unpushed conjunct,
    // sitting in the filter's group; the pushed join lives in its own
    // group below it.
    assert_eq!(memo.group(filter_group).members.len(), 2);
    let pushed = memo.group(filter_group).members[1];
    let Operator::Logic(LogicOp::Filter(unpushed)) = &memo.member(pushed).operator else {
        panic!("expected the unpushed filter as the alternative");
    };
    assert_eq!(unpushed.conjuncts.len(), 1);
    assert_eq!(
        memo.render_expr(unpushed.conjuncts[0]),
        memo.render_expr(p.mixed),
        "the alternative must carry only the unpushed conjunct; memo:\n{}",
        memo.dump()
    );

    let pushed_join_group = memo.member(pushed).children[0];
    assert_eq!(memo.group(pushed_join_group).members.len(), 1);
    let pushed_join = memo.group(pushed_join_group).members[0];
    let pushed_children = memo.member(pushed_join).children.clone();
    assert_eq!(pushed_children[1], right);

    let wrapper = pushed_children[0];
    assert_ne!(wrapper, left, "the pushed conjunct gets a NEW group");
    let wrapper_member = memo.group(wrapper).members[0];
    assert_eq!(
        memo.member(wrapper_member).operator,
        Operator::logic(LogicOp::filter(vec![p.left]))
    );
    assert_eq!(memo.member(wrapper_member).children, vec![left]);

    // The original join group is untouched and the pass is idempotent.
    assert_eq!(memo.group(join_group).members.len(), 1);
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
    assert_eq!(memo.group(filter_group).members.len(), 2);
}

#[test]
fn filter_pushdown_keeps_mixed_conjuncts_above() {
    let mut pool = ExprPool::new();
    let p = preds(&mut pool);
    let plan = filter_over(join_with(scan("t1"), scan("t2"), p.join), vec![p.mixed]);
    let mut memo = memo_with(pool);
    let filter_group = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(filter_group).members[0];
    let rule = FilterPushdown;

    assert!(rule.matches(&memo, filter_member));
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
    assert_eq!(memo.group(filter_group).members.len(), 1);
}

#[test]
fn filter_pushdown_splits_conjuncts_to_both_sides() {
    let mut pool = ExprPool::new();
    let p = preds(&mut pool);
    let plan = filter_over(
        join_with(scan("t1"), scan("t2"), p.join),
        vec![p.both_left, p.both_right],
    );
    let mut memo = memo_with(pool);
    let filter_group = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(filter_group).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_children = memo
        .member(memo.group(join_group).members[0])
        .children
        .clone();
    let rule = FilterPushdown;

    assert!(rule.apply(&mut memo, filter_member).unwrap());

    // one alternative member in the filter group, one wrapper per side
    assert_eq!(memo.group(filter_group).members.len(), 2);
    let pushed = memo.group(filter_group).members[1];
    let wrappers = memo.member(pushed).children.clone();
    assert_ne!(wrappers[0], join_children[0]);
    assert_ne!(wrappers[1], join_children[1]);
    let left_wrapper = memo.group(wrappers[0]).members[0];
    let right_wrapper = memo.group(wrappers[1]).members[0];
    assert_eq!(
        memo.member(left_wrapper).operator,
        Operator::logic(LogicOp::filter(vec![p.both_left]))
    );
    assert_eq!(
        memo.member(right_wrapper).operator,
        Operator::logic(LogicOp::filter(vec![p.both_right]))
    );

    // idempotent
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
}

#[test]
fn join_to_hash_join_adds_the_physical_twin() {
    let plan = join(scan("t1"), scan("t2"));
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let join_member = memo.group(root).members[0];
    let rule = JoinToHashJoin;

    assert!(rule.matches(&memo, join_member));
    assert!(rule.apply(&mut memo, join_member).unwrap());

    assert_eq!(memo.group(root).members.len(), 2);
    let physical = memo.group(root).members[1];
    assert_eq!(
        memo.member(physical).operator,
        Operator::physic(PhysicOp::hash_join(JoinType::Inner, vec![JOIN_PRED]))
    );
    assert_eq!(
        memo.member(physical).children,
        memo.member(join_member).children
    );

    // idempotent
    assert!(!rule.apply(&mut memo, join_member).unwrap());
    assert_eq!(memo.group(root).members.len(), 2);
}

#[test]
fn trivial_implementations_cover_scan_filter_project() {
    let plan = project_over(filter_over(scan("t1"), vec![ExprId::new(1)]));
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let rule = TrivialImplementation;

    // walk down: project group, filter group, scan group
    let project_member = memo.group(root).members[0];
    let filter_group = memo.member(project_member).children[0];
    let filter_member = memo.group(filter_group).members[0];
    let scan_group = memo.member(filter_member).children[0];
    let scan_member = memo.group(scan_group).members[0];

    assert!(rule.apply(&mut memo, scan_member).unwrap());
    assert!(rule.apply(&mut memo, filter_member).unwrap());
    assert!(rule.apply(&mut memo, project_member).unwrap());

    let scan_phys = memo.group(scan_group).members[1];
    assert_eq!(
        memo.member(scan_phys).operator,
        Operator::physic(PhysicOp::seq_scan(common::tid("t1")))
    );
    let filter_phys = memo.group(filter_group).members[1];
    assert!(matches!(
        memo.member(filter_phys).operator,
        Operator::Physic(PhysicOp::Filter { .. })
    ));
    let project_phys = memo.group(root).members[1];
    assert!(matches!(
        memo.member(project_phys).operator,
        Operator::Physic(PhysicOp::Project { .. })
    ));

    // all three physical twins landed in their own groups, idempotent
    assert!(!rule.apply(&mut memo, scan_member).unwrap());
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
    assert!(!rule.apply(&mut memo, project_member).unwrap());
}

#[test]
fn insert_group_dedups_to_the_existing_wrapper() {
    let mut memo = new_memo();
    let inner = register(&scan("t1"), &mut memo).unwrap();
    let op = LogicOp::filter(vec![ExprId::new(1)]);

    let (g1, ins1) = memo.insert_group(op.clone(), vec![inner]).unwrap();
    assert!(ins1.is_new());
    assert_eq!(memo.group(g1).members.len(), 1);

    let (g2, ins2) = memo.insert_group(op, vec![inner]).unwrap();
    assert!(!ins2.is_new());
    assert_eq!(g1, g2, "wrapper dedup reuses the existing member's group");
    assert_eq!(memo.group_count(), 2); // scan + one wrapper, not three
}

#[test]
fn rules_are_object_safe_and_dispatchable() {
    // the driver holds heterogeneous rules behind dyn — this only
    // compiles if the trait is object-safe and every rule implements it
    let rules: Vec<Box<dyn Rule>> = vec![
        Box::new(JoinCommute),
        Box::new(FilterPushdown),
        Box::new(JoinToHashJoin),
        Box::new(TrivialImplementation),
    ];
    assert_eq!(rules.len(), 4);
    let _: Vec<&'static str> = rules.iter().map(|r| r.name()).collect();
}

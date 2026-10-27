//! Step 4 acceptance tests: the four rules.
//!
//! Intentionally RED until the rules in `src/rule/mod.rs` implement the
//! `Rule` trait per the contracts in its header. Make them green, then
//! commit.

use std::sync::Arc;

use cascades_rs::catalog::Catalog;
use cascades_rs::memo::Memo;
use cascades_rs::plan::{
    BinaryExpr, BinaryKind, ColumnExpr, Expr, FilterOp, JoinOp, JoinType, LiteralExpr, LogicOp,
    Operator, PhysicalOp, PlanNode, ProjectOp, ScanOp,
};
use cascades_rs::register::register;
use cascades_rs::rule::{FilterPushdown, JoinCommute, JoinToHashJoin, Rule, TrivialImplementation};

fn new_memo() -> Memo {
    Memo::new(Arc::new(Catalog::new()))
}

fn memo_for(plan: &PlanNode<LogicOp>) -> Memo {
    Memo::new(Arc::new(Catalog::from_plan(plan)))
}

fn col(table: &str, name: &str) -> Expr {
    Expr::Column(ColumnExpr {
        table: table.into(),
        name: name.into(),
    })
}

fn lit(v: i64) -> Expr {
    Expr::Literal(LiteralExpr { value: v.into() })
}

fn eq(left: Expr, right: Expr) -> Expr {
    Expr::Binary(BinaryExpr {
        kind: BinaryKind::Eq,
        left: Box::new(left),
        right: Box::new(right),
    })
}

fn and(left: Expr, right: Expr) -> Expr {
    Expr::Binary(BinaryExpr {
        kind: BinaryKind::And,
        left: Box::new(left),
        right: Box::new(right),
    })
}

fn scan(table: &str) -> PlanNode<LogicOp> {
    PlanNode {
        op: LogicOp::Scan(ScanOp {
            table: table.into(),
        }),
        children: vec![],
    }
}

fn join(left: PlanNode<LogicOp>, right: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode {
        op: LogicOp::Join(JoinOp {
            join_type: JoinType::Inner,
            predicate: eq(col("t1", "id"), col("t2", "t1_id")),
        }),
        children: vec![left, right],
    }
}

fn filter_over(child: PlanNode<LogicOp>, predicate: Expr) -> PlanNode<LogicOp> {
    PlanNode {
        op: LogicOp::Filter(FilterOp { predicate }),
        children: vec![child],
    }
}

fn project_over(child: PlanNode<LogicOp>) -> PlanNode<LogicOp> {
    PlanNode {
        op: LogicOp::Project(ProjectOp {
            outputs: vec![col("t1", "id")],
        }),
        children: vec![child],
    }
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
    let plan = filter_over(join(scan("t1"), scan("t2")), eq(col("t1", "a"), lit(5)));
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap(); // filter group
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_children = memo
        .member(memo.group(join_group).members[0])
        .children
        .clone();
    let (left, right) = (join_children[0], join_children[1]);
    let rule = FilterPushdown;

    assert!(rule.matches(&memo, filter_member));
    assert!(rule.apply(&mut memo, filter_member).unwrap());

    // a wrapper filter group sits between the join and its left input
    let new_join = memo.group(join_group).members[1];
    assert_eq!(
        memo.member(new_join).operator,
        memo.member(memo.group(join_group).members[0]).operator
    );
    let new_join_children = memo.member(new_join).children.clone();
    let wrapper = new_join_children[0];
    assert_ne!(wrapper, left, "the pushed filter gets a NEW group");
    assert_eq!(new_join_children[1], right);
    assert_eq!(memo.group(wrapper).members.len(), 1);
    let pushed = memo.group(wrapper).members[0];
    assert_eq!(
        memo.member(pushed).operator,
        Operator::Logic(LogicOp::Filter(FilterOp {
            predicate: eq(col("t1", "a"), lit(5)),
        }))
    );
    assert_eq!(memo.member(pushed).children, vec![left]);

    // untouched: right side, root filter, original join member
    assert_eq!(memo.group(right).members.len(), 1);
    assert_eq!(memo.group(root).members.len(), 1);
    assert_eq!(memo.group(left).members.len(), 1);

    // the conjunct is already pushed — second pass inserts nothing
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
}

#[test]
fn filter_pushdown_keeps_mixed_conjuncts_above() {
    let plan = filter_over(
        join(scan("t1"), scan("t2")),
        eq(col("t1", "a"), col("t2", "b")),
    );
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(root).members[0];
    let rule = FilterPushdown;

    assert!(rule.matches(&memo, filter_member));
    assert!(!rule.apply(&mut memo, filter_member).unwrap());
    assert_eq!(memo.group(root).members.len(), 1);
}

#[test]
fn filter_pushdown_splits_conjuncts_to_both_sides() {
    let predicate = and(eq(col("t1", "a"), lit(5)), eq(col("t2", "b"), lit(7)));
    let plan = filter_over(join(scan("t1"), scan("t2")), predicate);
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let filter_member = memo.group(root).members[0];
    let join_group = memo.member(filter_member).children[0];
    let join_children = memo
        .member(memo.group(join_group).members[0])
        .children
        .clone();
    let rule = FilterPushdown;

    assert!(rule.apply(&mut memo, filter_member).unwrap());

    // both wrappers exist, one per side, each holding its own conjunct
    let new_join = memo.group(join_group).members[1];
    let wrappers = memo.member(new_join).children.clone();
    assert_ne!(wrappers[0], join_children[0]);
    assert_ne!(wrappers[1], join_children[1]);
    assert_eq!(memo.group(wrappers[0]).members.len(), 1);
    assert_eq!(memo.group(wrappers[1]).members.len(), 1);

    // second pass: the conjuncts are already pushed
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
        Operator::Physical(PhysicalOp::HashJoin {
            join_type: JoinType::Inner,
        })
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
    let plan = project_over(filter_over(scan("t1"), eq(col("t1", "a"), lit(5))));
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
        Operator::Physical(PhysicalOp::SeqScan { table: "t1".into() })
    );
    let filter_phys = memo.group(filter_group).members[1];
    assert!(matches!(
        memo.member(filter_phys).operator,
        Operator::Physical(PhysicalOp::Filter { .. })
    ));
    let project_phys = memo.group(root).members[1];
    assert!(matches!(
        memo.member(project_phys).operator,
        Operator::Physical(PhysicalOp::Project { .. })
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
    let pred = eq(col("t1", "a"), lit(5));
    let op = Operator::Logic(LogicOp::Filter(FilterOp {
        predicate: pred.clone(),
    }));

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

//! Step 2 acceptance tests: Memo arena, the two insert paths, and dedup.
//!
//! Intentionally RED until `src/memo/mod.rs` is implemented per the
//! contract in its header. Make them green, then commit.

use std::sync::Arc;

use cascades_rs::catalog::Catalog;
use cascades_rs::id::GroupId;
use cascades_rs::memo::{Memo, canonical_fingerprint};
use cascades_rs::plan::{
    BinaryExpr, BinaryKind, ColumnExpr, Expr, FilterOp, JoinOp, JoinType, LiteralExpr, LogicOp,
    Operator, PhysicalOp, PlanNode, ScanOp,
};

fn new_memo() -> Memo {
    Memo::new(Arc::new(Catalog::new()))
}

fn col(table: &str, name: &str) -> Expr {
    Expr::Column(ColumnExpr {
        table: table.into(),
        name: name.into(),
    })
}

fn eq(left: Expr, right: Expr) -> Expr {
    Expr::Binary(BinaryExpr {
        kind: BinaryKind::Eq,
        left: Box::new(left),
        right: Box::new(right),
    })
}

fn scan_node(table: &str) -> PlanNode<Operator> {
    PlanNode {
        op: Operator::Logic(LogicOp::Scan(ScanOp {
            table: table.into(),
        })),
        children: vec![],
    }
}

fn join_node(left: PlanNode<Operator>, right: PlanNode<Operator>) -> PlanNode<Operator> {
    PlanNode {
        op: Operator::Logic(LogicOp::Join(JoinOp {
            join_type: JoinType::Inner,
            predicate: eq(col("t1", "id"), col("t2", "t1_id")),
        })),
        children: vec![left, right],
    }
}

fn scan_op(table: &str) -> Operator {
    Operator::Logic(LogicOp::Scan(ScanOp {
        table: table.into(),
    }))
}

fn seq_scan_op(table: &str) -> Operator {
    Operator::Physical(PhysicalOp::SeqScan {
        table: table.into(),
    })
}

fn join_op() -> Operator {
    Operator::Logic(LogicOp::Join(JoinOp {
        join_type: JoinType::Inner,
        predicate: eq(col("t1", "id"), col("t2", "t1_id")),
    }))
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

    let mk = |v: i64| {
        Operator::Logic(LogicOp::Filter(FilterOp {
            predicate: Expr::Literal(LiteralExpr { value: v.into() }),
        }))
    };
    let a = memo.add_member(g, mk(1), vec![]).unwrap().id();
    let b = memo.add_member(g, mk(2), vec![]).unwrap().id();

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
    let fp = canonical_fingerprint(&scan_op("t1"));
    assert!(fp.contains(r#""scan""#));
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
    use cascades_rs::memo::MemoKey;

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

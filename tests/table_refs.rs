//! Table identity, table sets, and expression table references.

use std::sync::Arc;

use cascades_rs::catalog::Catalog;
use cascades_rs::memo::Memo;
use cascades_rs::plan::{Expr, JoinType, PlanNode};
use cascades_rs::register::register;
use cascades_rs::table::{TableId, TableRegistry, TableSet};

fn memo_for(plan: &cascades_rs::plan::PlanNode<cascades_rs::plan::LogicOp>) -> Memo {
    Memo::new(Arc::new(Catalog::from_plan(plan)))
}

fn col(table: &str, name: &str) -> Expr {
    Expr::column(table, name)
}

fn eq(left: Expr, right: Expr) -> Expr {
    Expr::eq(left, right)
}

#[test]
fn registry_interns_to_dense_ids() {
    let mut tables = TableRegistry::new();
    let t1 = tables.intern("t1");
    let t2 = tables.intern("t2");

    assert_eq!(t1, TableId::new(0));
    assert_eq!(t2, TableId::new(1));
    assert_eq!(tables.intern("t1"), t1, "interning is idempotent");
    assert_eq!(tables.len(), 2);

    assert_eq!(tables.id_of("t1"), Some(t1));
    assert_eq!(tables.id_of("nope"), None);
    assert_eq!(tables.name(t1), Some("t1"));
}

#[test]
fn table_set_bit_arithmetic() {
    let (a, b, c) = (TableId::new(0), TableId::new(1), TableId::new(70));

    let mut left = TableSet::new();
    left.insert(a);
    left.insert(b);
    assert!(left.contains(a) && left.contains(b) && !left.contains(c));
    assert_eq!(left.len(), 2);

    // grows past the first word
    let mut right = TableSet::new();
    right.insert(c);
    right.union_with(&left);
    assert_eq!(right.len(), 3);
    assert!(right.contains(c));

    assert!(left.is_subset(&right));
    assert!(!right.is_subset(&left));

    let ids: Vec<TableId> = right.iter().collect();
    assert_eq!(ids, vec![a, b, c]);
}

#[test]
fn conjuncts_split_on_and() {
    let expr = Expr::and(
        Expr::and(
            eq(col("t1", "a"), col("t1", "b")),
            eq(col("t1", "c"), col("t2", "d")),
        ),
        eq(col("t2", "e"), col("t2", "f")),
    );
    let parts = expr.conjuncts();
    assert_eq!(parts.len(), 3);

    // a single comparison is one conjunct
    let single = eq(col("t1", "a"), col("t2", "b"));
    assert_eq!(single.conjuncts().len(), 1);
}

#[test]
fn expr_table_refs_resolve_through_registry() {
    let mut tables = TableRegistry::new();
    tables.intern("t1");
    tables.intern("t2");

    let expr = Expr::and(
        eq(col("t1", "a"), col("t2", "b")),
        eq(col("t1", "c"), Expr::literal(5)),
    );
    let refs = expr.table_refs(&tables);
    assert_eq!(refs.len(), 2);
    assert!(refs.contains(tables.id_of("t1").unwrap()));
    assert!(refs.contains(tables.id_of("t2").unwrap()));

    let only_t1 = eq(col("t1", "a"), Expr::literal(5)).table_refs(&tables);
    assert_eq!(only_t1.len(), 1);
    assert!(only_t1.is_subset(&refs));
}

#[test]
fn unknown_table_refs_are_ignored() {
    let mut tables = TableRegistry::new();
    tables.intern("t1");

    // t9 was never interned: the ref is dropped, so the conjunct can
    // never be mistaken for a single-side predicate
    let refs = eq(col("t9", "a"), Expr::literal(1)).table_refs(&tables);
    assert!(refs.is_empty());
}

#[test]
fn memo_collects_group_tables() {
    let plan = PlanNode::join(
        PlanNode::scan("t1"),
        PlanNode::scan("t2"),
        JoinType::Inner,
        eq(col("t1", "id"), col("t2", "t1_id")),
    );
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();

    let t1 = memo.table_id("t1").expect("register interns scan keys");
    let t2 = memo.table_id("t2").unwrap();

    let all = memo.tables_of(root);
    assert_eq!(all, TableSet::from_ids([t1, t2]));

    // each side provides exactly its own table
    let children = memo.member(memo.group(root).members[0]).children.clone();
    assert_eq!(memo.tables_of(children[0]), TableSet::from_ids([t1]));
    assert_eq!(memo.tables_of(children[1]), TableSet::from_ids([t2]));
}

#[test]
fn pushdown_classification_is_a_subset_check() {
    // the shape FilterPushdown will use: conjunct refs vs each side
    let plan = PlanNode::join(
        PlanNode::scan("t1"),
        PlanNode::scan("t2"),
        JoinType::Inner,
        eq(col("t1", "id"), col("t2", "t1_id")),
    );
    let mut memo = memo_for(&plan);
    let root = register(&plan, &mut memo).unwrap();
    let sides = memo.member(memo.group(root).members[0]).children.clone();
    let (left, right) = (memo.tables_of(sides[0]), memo.tables_of(sides[1]));

    let left_only = eq(col("t1", "age"), Expr::literal(18)).table_refs(memo.tables());
    let mixed = eq(col("t1", "id"), col("t2", "t1_id")).table_refs(memo.tables());

    assert!(left_only.is_subset(&left));
    assert!(!left_only.is_subset(&right));
    assert!(!mixed.is_subset(&left));
    assert!(!mixed.is_subset(&right));
}

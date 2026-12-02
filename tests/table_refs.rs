//! Table identity, table sets, and pooled expression table references.

mod common;

use std::sync::Arc;

use cascades_rs::context::PlanContext;
use cascades_rs::id::ExprId;
use cascades_rs::id::TableId;
use cascades_rs::input::register;
use cascades_rs::memo::Memo;
use cascades_rs::plan::{Expr, JoinType, PlanNode};
use cascades_rs::pools::ExprPool;
use cascades_rs::pools::{TableRegistry, TableSet};

fn col(pool: &mut ExprPool, table: &str, name: &str) -> ExprId {
    pool.intern(Expr::column(common::tid(table), name))
}

fn eq(pool: &mut ExprPool, left: ExprId, right: ExprId) -> ExprId {
    pool.intern(Expr::eq(left, right))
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
    let mut pool = ExprPool::new();
    let a = col(&mut pool, "t1", "a");
    let b = col(&mut pool, "t1", "b");
    let c = col(&mut pool, "t1", "c");
    let d = col(&mut pool, "t2", "d");
    let e = col(&mut pool, "t2", "e");
    let f = col(&mut pool, "t2", "f");

    let first = eq(&mut pool, a, b);
    let second = eq(&mut pool, c, d);
    let third = eq(&mut pool, e, f);
    let nested = pool.intern(Expr::and(first, second));
    let all = pool.intern(Expr::and(nested, third));

    let parts = pool.conjuncts(all);
    assert_eq!(parts.len(), 3);

    // a single comparison is one conjunct
    assert_eq!(pool.conjuncts(first).len(), 1);
}

#[test]
fn expr_table_refs_are_id_traversals() {
    let (t1, t2) = (common::tid("t1"), common::tid("t2"));

    let mut pool = ExprPool::new();
    let t1a = col(&mut pool, "t1", "a");
    let t2b = col(&mut pool, "t2", "b");
    let t1c = col(&mut pool, "t1", "c");
    let five = pool.intern(Expr::literal(5));

    let mixed = pool.intern(Expr::eq(t1a, t2b));
    let only_t1 = pool.intern(Expr::eq(t1c, five));
    let joined = pool.intern(Expr::and(mixed, only_t1));

    let refs = pool.table_refs(joined);
    assert_eq!(refs.len(), 2);
    assert!(refs.contains(t1));
    assert!(refs.contains(t2));

    let single = pool.table_refs(only_t1);
    assert_eq!(single.len(), 1);
    assert!(single.is_subset(&refs));
}

#[test]
fn memo_collects_group_tables() {
    let mut pool = ExprPool::new();
    let t1_id = col(&mut pool, "t1", "id");
    let t2_id = col(&mut pool, "t2", "t1_id");
    let pred = eq(&mut pool, t1_id, t2_id);

    let plan = PlanNode::join(
        PlanNode::scan(common::tid("t1")),
        PlanNode::scan(common::tid("t2")),
        JoinType::Inner,
        vec![pred],
    );
    let ctx = PlanContext::new(common::catalog().clone(), pool);
    let mut memo = Memo::new(Arc::new(ctx));
    let root = register(&plan, &mut memo).unwrap();

    let t1 = common::tid("t1");
    let t2 = common::tid("t2");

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
    let mut pool = ExprPool::new();
    let t1_id = col(&mut pool, "t1", "id");
    let t2_id = col(&mut pool, "t2", "t1_id");
    let join_pred = eq(&mut pool, t1_id, t2_id);
    let t1_age = col(&mut pool, "t1", "age");
    let eighteen = pool.intern(Expr::literal(18));
    let left_only = eq(&mut pool, t1_age, eighteen);

    let plan = PlanNode::join(
        PlanNode::scan(common::tid("t1")),
        PlanNode::scan(common::tid("t2")),
        JoinType::Inner,
        vec![join_pred],
    );
    let ctx = PlanContext::new(common::catalog().clone(), pool);
    let mut memo = Memo::new(Arc::new(ctx));
    let root = register(&plan, &mut memo).unwrap();
    let sides = memo.member(memo.group(root).members[0]).children.clone();
    let (left, right) = (memo.tables_of(sides[0]), memo.tables_of(sides[1]));

    let refs = memo.exprs().table_refs(left_only);
    let mixed = memo.exprs().table_refs(join_pred);

    assert!(refs.is_subset(&left));
    assert!(!refs.is_subset(&right));
    assert!(!mixed.is_subset(&left));
    assert!(!mixed.is_subset(&right));
}

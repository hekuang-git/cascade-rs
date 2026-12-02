//! Expression pool and lowering: interning, bottom-up lowering, and the
//! CNF normalization applied to filter/join predicates. The other pool
//! tests (conjuncts, table refs) live in `table_refs.rs`.

mod common;

use cascades_rs::id::ExprId;
use cascades_rs::input::{lower_expr, lower_plan};
use cascades_rs::plan::{
    BinaryKind, Expr, JoinType, JsonBinaryExpr, JsonColumnExpr, JsonExpr, JsonFilterOp, JsonJoinOp,
    JsonLogicOp, JsonProjectOp, JsonScanOp, LogicOp, PlanNode,
};
use cascades_rs::pools::ExprPool;

fn col(pool: &mut ExprPool, table: &str, name: &str) -> ExprId {
    pool.intern(Expr::column(common::tid(table), name))
}

#[test]
fn structurally_equal_exprs_share_one_id() {
    let mut pool = ExprPool::new();

    let a = pool.intern(Expr::column(common::tid("t1"), "id"));
    let b = pool.intern(Expr::column(common::tid("t1"), "id"));
    assert_eq!(a, b, "structural equality must map to one id");
    assert_eq!(pool.len(), 1);

    let c = col(&mut pool, "t1", "id");
    let five = pool.intern(Expr::literal(5));
    let eq1 = pool.intern(Expr::eq(c, five));
    let eq2 = pool.intern(Expr::eq(c, five));
    assert_eq!(eq1, eq2);
    assert_eq!(pool.len(), 3); // column, literal, equality
}

#[test]
fn distinct_exprs_get_distinct_ids() {
    let mut pool = ExprPool::new();
    let a = pool.intern(Expr::column(common::tid("t1"), "id"));
    let b = pool.intern(Expr::column(common::tid("t2"), "id"));
    let c = pool.intern(Expr::literal(1));
    let d = pool.intern(Expr::literal(2));

    assert_ne!(a, b);
    assert_ne!(c, d);
    assert_eq!(pool.len(), 4);
}

#[test]
fn different_shapes_never_share_an_id() {
    // The parent key holds only child ids; this pins that the key still
    // distinguishes kind, operand order, and operand identity.
    let mut pool = ExprPool::new();
    let a = col(&mut pool, "t1", "a");
    let b = col(&mut pool, "t1", "b");
    let c = col(&mut pool, "t1", "c");

    let and_ab = pool.intern(Expr::binary(cascades_rs::plan::BinaryKind::And, a, b));
    let or_ab = pool.intern(Expr::binary(cascades_rs::plan::BinaryKind::Or, a, b));
    let and_ba = pool.intern(Expr::binary(cascades_rs::plan::BinaryKind::And, b, a));
    let and_ac = pool.intern(Expr::binary(cascades_rs::plan::BinaryKind::And, a, c));

    let ids = [and_ab, or_ab, and_ba, and_ac];
    for (i, x) in ids.iter().enumerate() {
        for y in &ids[i + 1..] {
            assert_ne!(x, y, "distinct shapes must not share an id");
        }
    }
}

#[test]
fn lower_expr_produces_bound_ids() {
    let mut pool = ExprPool::new();
    let json = JsonExpr::Binary(cascades_rs::plan::JsonBinaryExpr {
        kind: cascades_rs::plan::BinaryKind::Eq,
        left: Box::new(JsonExpr::Column(cascades_rs::plan::JsonColumnExpr {
            table: "t1".into(),
            name: "id".into(),
        })),
        right: Box::new(JsonExpr::Literal(cascades_rs::plan::LiteralExpr {
            value: 7.into(),
        })),
    });

    let id = lower_expr(&json, &mut pool, common::catalog());
    assert!(
        matches!(pool.expr(id), Expr::Binary(b) if b.kind == cascades_rs::plan::BinaryKind::Eq)
    );

    // the children are pool entries too
    let Expr::Binary(binary) = pool.expr(id) else {
        unreachable!()
    };
    assert!(matches!(pool.expr(binary.left), Expr::Column(_)));
    assert!(matches!(pool.expr(binary.right), Expr::Literal(_)));
}

#[test]
fn lower_plan_preserves_shape_and_interns_predicates() {
    let json = PlanNode::new(
        JsonLogicOp::Join(JsonJoinOp {
            join_type: JoinType::Inner,
            predicate: JsonExpr::Column(cascades_rs::plan::JsonColumnExpr {
                table: "t1".into(),
                name: "id".into(),
            }),
        }),
        vec![
            PlanNode::new(
                JsonLogicOp::Scan(cascades_rs::plan::JsonScanOp { table: "t1".into() }),
                vec![],
            ),
            PlanNode::new(
                JsonLogicOp::Project(JsonProjectOp {
                    outputs: vec![JsonExpr::Literal(cascades_rs::plan::LiteralExpr {
                        value: 1.into(),
                    })],
                }),
                vec![PlanNode::new(
                    JsonLogicOp::Scan(cascades_rs::plan::JsonScanOp { table: "t2".into() }),
                    vec![],
                )],
            ),
        ],
    );

    let mut pool = ExprPool::new();
    let bound = lower_plan(&json, &mut pool, common::catalog());

    let LogicOp::Join(join) = &bound.op else {
        panic!("root should be a join");
    };
    assert_eq!(join.conjuncts.len(), 1);
    assert!(matches!(pool.expr(join.conjuncts[0]), Expr::Column(_)));
    assert_eq!(bound.children.len(), 2);

    let LogicOp::Project(project) = &bound.children[1].op else {
        panic!("second child should be a project");
    };
    assert_eq!(project.outputs.len(), 1);
    assert!(matches!(pool.expr(project.outputs[0]), Expr::Literal(_)));
}

#[test]
fn lowering_reuses_ids_for_equal_predicates() {
    // two structurally identical predicates lowered into one pool must
    // yield one id — this is what keeps memo dedup intact
    let mut pool = ExprPool::new();
    let json = JsonExpr::Column(cascades_rs::plan::JsonColumnExpr {
        table: "t1".into(),
        name: "id".into(),
    });

    let first = lower_expr(&json, &mut pool, common::catalog());
    let second = lower_expr(&json, &mut pool, common::catalog());
    assert_eq!(first, second);
    assert_eq!(pool.len(), 1);
}

fn json_col(table: &str, name: &str) -> JsonExpr {
    JsonExpr::Column(JsonColumnExpr {
        table: table.into(),
        name: name.into(),
    })
}

fn json_and(left: JsonExpr, right: JsonExpr) -> JsonExpr {
    JsonExpr::Binary(JsonBinaryExpr {
        kind: BinaryKind::And,
        left: Box::new(left),
        right: Box::new(right),
    })
}

fn filter_plan(predicate: JsonExpr) -> PlanNode<JsonLogicOp> {
    let scan = PlanNode::new(JsonLogicOp::Scan(JsonScanOp { table: "t1".into() }), vec![]);
    PlanNode::new(JsonLogicOp::Filter(JsonFilterOp { predicate }), vec![scan])
}

#[test]
fn lowering_normalizes_conjunct_lists() {
    let mut pool = ExprPool::new();
    let catalog = common::catalog();

    let a = json_col("t1", "a");
    let b = json_col("t1", "b");

    // nested AND with a duplicate, in a different order
    let plan1 = filter_plan(json_and(b.clone(), json_and(a.clone(), b.clone())));
    let plan2 = filter_plan(json_and(a, b));

    let bound1 = lower_plan(&plan1, &mut pool, catalog);
    let bound2 = lower_plan(&plan2, &mut pool, catalog);

    let LogicOp::Filter(first) = &bound1.op else {
        unreachable!()
    };
    let LogicOp::Filter(second) = &bound2.op else {
        unreachable!()
    };

    assert_eq!(first.conjuncts.len(), 2, "flattened and deduplicated");
    assert_eq!(
        first.conjuncts, second.conjuncts,
        "canonical order independent of input order"
    );
    assert!(first.conjuncts.windows(2).all(|w| w[0] < w[1]));
}

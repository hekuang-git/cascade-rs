//! Expression pool and lowering — the two pieces of the pooling patch
//! that are still to be implemented.
//!
//! RED until `ExprPool::intern` deduplicates and `lower` walks the JSON
//! tree. The other pool tests (conjuncts, table refs) live in
//! `table_refs.rs`.

mod common;

use cascades_rs::expr_pool::ExprPool;
use cascades_rs::id::ExprId;
use cascades_rs::lower::{lower_expr, lower_plan};
use cascades_rs::plan::{
    Expr, JoinType, JsonExpr, JsonJoinOp, JsonLogicOp, JsonProjectOp, LogicOp, PlanNode,
};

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
    assert!(matches!(pool.expr(join.predicate), Expr::Column(_)));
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

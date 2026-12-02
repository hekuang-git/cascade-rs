//! Lowering: JSON plan → bound plan + expression ids.
//!
//! The only place that converts inline expression trees into pool ids.
//! For every operator payload, each `JsonExpr` is interned (children
//! first, so a node is built from ids that already exist) and replaced
//! by its [`ExprId`].
//!
//! Columns resolve their relation key through the catalog; scans
//! resolve theirs to a `TableId`.
//!
//! Notes:
//! - Lowering does not normalize expressions: identity is whatever
//!   structure the JSON contains (`1+3` and `3+1` stay distinct). See
//!   the input contract in the README.
//! - Lowering does not validate arity; `register` does that on the
//!   bound tree.
//! - Both functions are pure tree walks except for the pool mutation;
//!   no memo access.

use crate::context::PlanContext;
use crate::id::ExprId;
use crate::meta::Catalog;
use crate::plan::{
    BinaryKind, JsonBinaryExpr, JsonColumnExpr, JsonExpr, JsonFilterOp, JsonJoinOp, JsonLogicOp,
    JsonProjectOp, JsonScanOp, LiteralExpr, LogicOp, PlanNode,
};
use crate::pools::ExprPool;

/// Build the query context and lower `plan` into the bound form.
/// The returned plan is ready for `register`.
pub fn build(plan: &PlanNode<JsonLogicOp>) -> (PlanContext, PlanNode<LogicOp>) {
    let catalog = Catalog::from_json_plan(plan);
    let mut exprs = ExprPool::new();
    let bound = lower_plan(plan, &mut exprs, &catalog);
    (PlanContext::new(catalog, exprs), bound)
}

/// Lower one inline expression tree to a pooled id.
pub fn lower_expr(expr: &JsonExpr, pool: &mut ExprPool, catalog: &Catalog) -> ExprId {
    match &expr {
        JsonExpr::Column(JsonColumnExpr { table, name }) => {
            let table_id = catalog.id_of(table).expect("missing scan key");
            let column_expr = crate::plan::Expr::Column(crate::plan::ColumnExpr {
                table: table_id,
                name: name.clone(),
            });
            pool.intern(column_expr)
        }
        JsonExpr::Literal(LiteralExpr { value }) => {
            let literal_expr = crate::plan::Expr::Literal(crate::plan::LiteralExpr {
                value: value.clone(),
            });
            pool.intern(literal_expr)
        }
        JsonExpr::Binary(JsonBinaryExpr { kind, left, right }) => {
            let left_id = lower_expr(left, pool, catalog);
            let right_id = lower_expr(right, pool, catalog);
            let binary_expr = crate::plan::Expr::Binary(crate::plan::BinaryExpr {
                kind: *kind,
                left: left_id,
                right: right_id,
            });
            pool.intern(binary_expr)
        }
    }
}

/// Lower a predicate into its CNF conjuncts: top-level `AND`s are
/// flattened; each resulting atom is lowered and interned. The operator
/// constructors then canonicalize the list (sort by id, dedup).
fn lower_conjuncts(expr: &JsonExpr, pool: &mut ExprPool, catalog: &Catalog) -> Vec<ExprId> {
    let mut out = Vec::new();
    collect_conjuncts(expr, pool, catalog, &mut out);
    out
}

fn collect_conjuncts(
    expr: &JsonExpr,
    pool: &mut ExprPool,
    catalog: &Catalog,
    out: &mut Vec<ExprId>,
) {
    match expr {
        JsonExpr::Binary(binary) if binary.kind == BinaryKind::And => {
            collect_conjuncts(&binary.left, pool, catalog, out);
            collect_conjuncts(&binary.right, pool, catalog, out);
        }
        _ => out.push(lower_expr(expr, pool, catalog)),
    }
}

/// Lower a whole JSON plan into the bound form.
///
/// `catalog` must already have interned every scan key (that is what
/// `Catalog::from_json_plan` does); a missing key is a lowering bug and
/// panics rather than silently producing an unresolvable plan.
pub fn lower_plan(
    plan: &PlanNode<JsonLogicOp>,
    pool: &mut ExprPool,
    catalog: &Catalog,
) -> PlanNode<LogicOp> {
    let children = plan
        .children
        .iter()
        .map(|child| lower_plan(child, pool, catalog))
        .collect();

    match &plan.op {
        JsonLogicOp::Join(JsonJoinOp {
            join_type,
            predicate,
        }) => {
            let conjuncts = lower_conjuncts(predicate, pool, catalog);
            PlanNode::new(LogicOp::join(*join_type, conjuncts), children)
        }
        JsonLogicOp::Filter(JsonFilterOp { predicate }) => {
            let conjuncts = lower_conjuncts(predicate, pool, catalog);
            PlanNode::new(LogicOp::filter(conjuncts), children)
        }
        JsonLogicOp::Project(JsonProjectOp { outputs }) => {
            let output_ids = outputs
                .iter()
                .map(|output| lower_expr(output, pool, catalog))
                .collect();
            PlanNode::new(
                LogicOp::Project(crate::plan::ProjectOp {
                    outputs: output_ids,
                }),
                children,
            )
        }
        JsonLogicOp::Scan(JsonScanOp { table }) => {
            let tableid = catalog.get_key(table.as_str());
            PlanNode::new(
                LogicOp::Scan(crate::plan::ScanOp { table: tableid }),
                children,
            )
        }
    }
}

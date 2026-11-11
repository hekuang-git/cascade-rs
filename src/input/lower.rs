//! Lowering: JSON plan → bound plan + expression ids.
//!
//! The only place that converts inline expression trees into pool ids.
//! For every operator payload, each `JsonExpr` is interned (children
//! first, so a node is built from ids that already exist) and replaced
//! by its [`ExprId`].
//!
//! # TODO: implement (Koren)
//!
//! ```text
//! fn lower_expr(expr: &JsonExpr, pool: &mut ExprPool, catalog: &Catalog)
//!     -> ExprId
//!     // Column: resolve its relation key through catalog.id_of, then
//!     //         intern Expr::column(table_id, name).
//!     // Literal: intern directly.
//!     // Binary: lower left and right first, then intern
//!     //         Expr::binary(kind, left_id, right_id).
//!
//! fn lower_plan(plan: &PlanNode<JsonLogicOp>, pool: &mut ExprPool)
//!     -> PlanNode<LogicOp>
//!     // Recurse on children; map payloads:
//!     //   Join    -> LogicOp::join(join_type, lower_expr(predicate))
//!     //   Filter  -> LogicOp::filter(lower_expr(predicate))
//!     //   Project -> LogicOp::project(outputs.map(lower_expr))
//!     //   Scan    -> LogicOp::scan(table)
//! ```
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
    JsonBinaryExpr, JsonColumnExpr, JsonExpr, JsonFilterOp, JsonJoinOp, JsonLogicOp, JsonProjectOp,
    JsonScanOp, LiteralExpr, LogicOp, PlanNode,
};
use crate::pools::ExprPool;

/// Build the query context and lower `plan` into the bound form.
/// The returned plan is ready for `register`.
pub fn build(plan: &PlanNode<JsonLogicOp>) -> (PlanContext, PlanNode<LogicOp>) {
    let mut catalog = Catalog::from_json_plan(plan);
    let mut exprs = ExprPool::new();
    let bound = lower_plan(plan, &mut exprs, &mut catalog);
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
            let pred_id = lower_expr(&predicate, pool, catalog);
            PlanNode::new(
                LogicOp::Join(crate::plan::JoinOp {
                    join_type: *join_type,
                    predicate: pred_id,
                }),
                children,
            )
        }
        JsonLogicOp::Filter(JsonFilterOp { predicate }) => {
            let pred_id = lower_expr(&predicate, pool, catalog);
            PlanNode::new(
                LogicOp::Filter(crate::plan::FilterOp { predicate: pred_id }),
                children,
            )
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

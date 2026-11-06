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
use crate::plan::{JsonExpr, JsonLogicOp, LogicOp, PlanNode};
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
    let _ = (expr, pool, catalog);
    todo!("lower_expr")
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
    let _ = (plan, pool, catalog);
    todo!("lower_plan")
}

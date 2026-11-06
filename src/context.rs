//! Per-query state the optimizer reads but does not own.
//!
//! A [`PlanContext`] holds the two immutable side tables built before
//! the memo exists:
//!
//! - the [`Catalog`] (relation keys → dense [`TableId`]s),
//! - the [`ExprPool`] (expression structures → dense [`ExprId`]s).
//!
//! The memo holds an `Arc<PlanContext>` and can only read it. Building
//! the context is therefore also the lowering step: JSON plans become
//! bound plans here, with every name and expression interned.
//!
//! This is where column types, statistics and indexes will live once
//! they exist; keeping them out of the memo is what makes a future
//! shared catalog a move rather than a rewrite.

use crate::catalog::Catalog;
use crate::expr_pool::ExprPool;
use crate::id::ExprId;
use crate::lower::lower_plan;
use crate::plan::{Expr, JsonLogicOp, LogicOp, PlanNode};

/// The immutable side tables for one query.
#[derive(Debug, Default)]
pub struct PlanContext {
    catalog: Catalog,
    exprs: ExprPool,
}

impl PlanContext {
    pub fn new(catalog: Catalog, exprs: ExprPool) -> Self {
        Self { catalog, exprs }
    }

    /// An empty context — for tests that build bound plans by hand.
    pub fn empty() -> Self {
        Self::default()
    }

    /// Build the context for `plan` and lower it into the bound form.
    /// The returned plan is ready for `register`.
    pub fn from_json_plan(plan: &PlanNode<JsonLogicOp>) -> (Self, PlanNode<LogicOp>) {
        let catalog = Catalog::from_json_plan(plan);
        let mut exprs = ExprPool::new();
        let bound = lower_plan(plan, &mut exprs, &catalog);
        (Self::new(catalog, exprs), bound)
    }

    /// The query's catalog.
    pub fn catalog(&self) -> &Catalog {
        &self.catalog
    }

    /// The query's expression pool.
    pub fn exprs(&self) -> &ExprPool {
        &self.exprs
    }

    /// The expression pool, mutably — for building bound plans before
    /// the context is shared (tests, lowering).
    pub fn exprs_mut(&mut self) -> &mut ExprPool {
        &mut self.exprs
    }

    /// The expression behind `id`.
    pub fn expr(&self, id: ExprId) -> &Expr {
        self.exprs.expr(id)
    }
}

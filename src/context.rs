//! Per-query state the optimizer reads but does not own.
//!
//! A [`PlanContext`] holds the two immutable side tables built before
//! the memo exists:
//!
//! - the [`Catalog`] (static metadata: relation keys → dense ids, later
//!   column types, statistics and indexes),
//! - the [`ExprPool`](crate::pools::ExprPool) (expression structures →
//!   dense ids).
//!
//! The memo holds an `Arc<PlanContext>` and can only read it. The
//! context is built by `crate::input::build`, which is also the lowering
//! step: JSON plans become bound plans there, with every name and
//! expression interned.

use crate::id::ExprId;
use crate::meta::Catalog;
use crate::plan::Expr;
use crate::pools::ExprPool;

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

//! Per-query metadata the optimizer reads but does not own.
//!
//! [`Catalog`] is built once from the input plan, before the memo
//! exists, and is then shared read-only: the memo holds an
//! `Arc<Catalog>` and can only ask questions of it. Table ids are
//! assigned here — eager interning of every scan's relation key — so
//! the rest of the optimizer works on dense numbers.
//!
//! This is also where column types, statistics and indexes will live
//! once they exist. Keeping them out of the memo is what makes a future
//! global/shared catalog a move rather than a rewrite.

use crate::plan::{LogicOp, PlanNode};
use crate::table::{TableId, TableRegistry};

/// Metadata for one query: currently just the relation-key interner.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    tables: TableRegistry,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the catalog for `plan`: every scan's relation key gets a
    /// dense id, in first-seen order.
    pub fn from_plan(plan: &PlanNode<LogicOp>) -> Self {
        let mut catalog = Self::new();
        catalog.intern_plan(plan);
        catalog
    }

    /// Intern the scans of one more plan subtree. Idempotent, so this
    /// can be called once per plan that will be registered into the
    /// same memo.
    pub fn intern_plan(&mut self, plan: &PlanNode<LogicOp>) {
        if let LogicOp::Scan(scan) = &plan.op {
            self.tables.intern(&scan.table);
        }
        for child in &plan.children {
            self.intern_plan(child);
        }
    }

    /// The relation-key interner.
    pub fn tables(&self) -> &TableRegistry {
        &self.tables
    }

    /// The id of `key`, if it has been interned.
    pub fn id_of(&self, key: &str) -> Option<TableId> {
        self.tables.id_of(key)
    }

    /// The key behind `id`, if any.
    pub fn name(&self, id: TableId) -> Option<&str> {
        self.tables.name(id)
    }

    pub fn len(&self) -> usize {
        self.tables.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tables.is_empty()
    }
}

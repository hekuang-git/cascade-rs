//! Per-query metadata the optimizer reads but does not own.
//!
//! [`Catalog`] is built once from the input plan, before the memo
//! exists, and is then shared read-only: the memo holds an
//! `Arc<PlanContext>` containing it and can only ask questions. Table
//! ids are assigned here — eager interning of every scan's relation
//! key — so the rest of the optimizer works on dense numbers.
//!
//! This is also where column types, statistics and indexes will live
//! once they exist. Keeping them out of the memo is what makes a future
//! global/shared catalog a move rather than a rewrite.

use crate::id::TableId;
use crate::plan::{JsonLogicOp, PlanNode};
use crate::pools::TableRegistry;

/// Metadata for one query: currently just the relation-key interner.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    tables: TableRegistry,
}

impl Catalog {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build the catalog for a JSON plan: every scan's relation key gets
    /// a dense id, in first-seen order.
    pub fn from_json_plan(plan: &PlanNode<JsonLogicOp>) -> Self {
        let mut catalog = Self::new();
        catalog.intern_json_plan(plan);
        catalog
    }

    /// Intern the scans of one more JSON plan subtree. Idempotent.
    pub fn intern_json_plan(&mut self, plan: &PlanNode<JsonLogicOp>) {
        if let JsonLogicOp::Scan(scan) = &plan.op {
            self.tables.intern(&scan.table);
        }
        for child in &plan.children {
            self.intern_json_plan(child);
        }
    }

    /// Intern one relation key, returning its dense id. Used by
    /// lowering (which is fed an already-interning catalog) and by
    /// tests that build bound plans by hand.
    pub fn intern_key(&mut self, key: &str) -> TableId {
        self.tables.intern(key)
    }

    pub fn get_key(&self, key: &str) -> TableId {
        self.tables.id_of(key).unwrap()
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

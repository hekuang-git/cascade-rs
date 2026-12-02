//! Per-query expression interning.
//!
//! Every expression a plan mentions is stored once in a pool and
//! referenced by [`ExprId`]. Operators therefore carry a 4-byte handle
//! instead of a tree, structurally equal expressions share storage, and
//! rewriting an expression means interning a new node and re-pointing
//! parents — never mutating a node in place (other holders would see
//! the change).
//!
//! Identity is structural and syntactic: two expressions share an id iff
//! their canonical JSON is equal. No algebraic normalization happens
//! here — `1+3` and `3+1` are different expressions, as are `a AND b`
//! and `b AND a`. A producer that wants such forms merged must normalize
//! them before emitting JSON (see the input contract in the README).
//!
//! # Why id equality is structural equality
//!
//! Interning is structural induction. Leaves key on their full content
//! (relation id + column name; literal JSON). An inner node keys on its
//! kind plus its children's ids, and by the induction hypothesis equal
//! child ids mean equal child subtrees — so equal parent keys mean equal
//! parent trees. A parent's key is therefore complete even though it
//! stores only child ids, the way a Merkle node commits to its subtree
//! through its children's digests. The id map compares whole strings on
//! lookup, so a hash collision cannot merge two different keys.
//!
//! Assumptions: literals are JSON-representable (finite numbers, no
//! NaN; the input is JSON, so this holds), and `serde_json`'s object
//! maps are ordered (the default `BTreeMap`), so equal values serialize
//! to equal strings. Enabling `preserve_order` would break the latter —
//! it could only cause missed sharing, never false merges.
//!
//! The pool is built during lowering and is immutable afterwards; the
//! memo holds it through [`PlanContext`](crate::context::PlanContext).

use std::collections::HashMap;

use super::table::{TableRegistry, TableSet};
use crate::id::ExprId;
use crate::plan::{BinaryKind, Expr};

/// One id per distinct expression structure.
#[derive(Debug, Default)]
pub struct ExprPool {
    exprs: Vec<Expr>,
    /// Identity key (canonical JSON) → id.
    ids: HashMap<String, ExprId>,
}

impl ExprPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Intern `expr`, returning its id. Structurally equal expressions
    /// share one id: the key is the canonical JSON (children are already
    /// ids, so it stays short), and a hit returns the existing id.
    pub fn intern(&mut self, expr: Expr) -> ExprId {
        let sig = expr.signature();
        if let Some(&id) = self.ids.get(&sig) {
            return id;
        }
        let id = ExprId::new(self.exprs.len() as u32);
        self.exprs.push(expr);
        self.ids.insert(sig, id);
        id
    }

    /// Render `id` as a compact s-expression with relation names, for
    /// debugging and assertion messages.
    pub fn render(&self, id: ExprId, tables: &TableRegistry) -> String {
        match self.expr(id) {
            Expr::Column(column) => format!(
                "{}.{}",
                tables.name(column.table).unwrap_or("?"),
                column.name
            ),
            Expr::Literal(literal) => literal.value.to_string(),
            Expr::Binary(binary) => format!(
                "({} {} {})",
                format!("{:?}", binary.kind).to_lowercase(),
                self.render(binary.left, tables),
                self.render(binary.right, tables)
            ),
        }
    }

    /// The expression behind `id`.
    pub fn expr(&self, id: ExprId) -> &Expr {
        &self.exprs[id.index()]
    }

    pub fn len(&self) -> usize {
        self.exprs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.exprs.is_empty()
    }

    /// Split an expression on top-level `AND`s; returns the conjunct
    /// ids. A non-conjunction is its own single conjunct.
    pub fn conjuncts(&self, id: ExprId) -> Vec<ExprId> {
        let mut out = Vec::new();
        self.collect_conjuncts(id, &mut out);
        out
    }

    fn collect_conjuncts(&self, id: ExprId, out: &mut Vec<ExprId>) {
        match self.expr(id) {
            Expr::Binary(binary) if binary.kind == BinaryKind::And => {
                self.collect_conjuncts(binary.left, out);
                self.collect_conjuncts(binary.right, out);
            }
            _ => out.push(id),
        }
    }

    /// Preorder traversal of the DAG reachable from `root`: the node
    /// first, then its children, each id visited once even when several
    /// parents share it.
    pub fn visit(&self, root: ExprId, f: &mut impl FnMut(ExprId, &Expr)) {
        let mut visited = std::collections::HashSet::new();
        self.visit_inner(root, &mut visited, f);
    }

    fn visit_inner(
        &self,
        id: ExprId,
        visited: &mut std::collections::HashSet<ExprId>,
        f: &mut impl FnMut(ExprId, &Expr),
    ) {
        if !visited.insert(id) {
            return;
        }
        let expr = self.expr(id);
        f(id, expr);
        if let Expr::Binary(binary) = expr {
            self.visit_inner(binary.left, visited, f);
            self.visit_inner(binary.right, visited, f);
        }
    }

    /// The set of tables `id` references. Columns already carry table
    /// ids, so this is a pure id traversal — no registry lookups.
    pub fn table_refs(&self, id: ExprId) -> TableSet {
        let mut out = TableSet::new();
        self.collect_table_refs(id, &mut out);
        out
    }

    fn collect_table_refs(&self, id: ExprId, out: &mut TableSet) {
        match self.expr(id) {
            Expr::Column(column) => out.insert(column.table),
            Expr::Literal(_) => {}
            Expr::Binary(binary) => {
                self.collect_table_refs(binary.left, out);
                self.collect_table_refs(binary.right, out);
            }
        }
    }
}

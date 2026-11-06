//! Table identity and table-set arithmetic.
//!
//! The memo interns relation keys (see `ScanOp::table`) into dense
//! [`TableId`]s once, at registration. Everything downstream — rule
//! applicability, filter pushdown classification — works on ids and
//! bitsets, never on strings.
//!
//! [`TableSet`] is a small bitset over ids: cheap to copy, union and
//! compare, which is exactly what rules ask when they need to know
//! "which tables does this expression reference, and which tables can
//! this subtree produce?".

use std::collections::HashMap;
use std::fmt;

/// Dense identifier of one relation instance within one memo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub struct TableId(u32);

impl TableId {
    /// Wrap a raw id.
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Usable directly as a `Vec` index.
    pub const fn index(self) -> usize {
        self.0 as usize
    }

    /// The raw id.
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl fmt::Display for TableId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "T{}", self.0)
    }
}

/// Relation-key interner for one memo.
///
/// Keys are the strings carried by scans and column refs; ids are
/// assigned in first-seen order and stay stable for the memo's
/// lifetime. Interning is idempotent, so registering the same key
/// twice yields the same id.
#[derive(Debug, Clone, Default)]
pub struct TableRegistry {
    names: Vec<String>,
    ids: HashMap<String, TableId>,
}

impl TableRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Intern `key`, returning its stable dense id.
    pub fn intern(&mut self, key: &str) -> TableId {
        if let Some(&id) = self.ids.get(key) {
            return id;
        }
        let id = TableId::new(self.names.len() as u32);
        self.names.push(key.to_owned());
        self.ids.insert(key.to_owned(), id);
        id
    }

    /// The id of `key`, if it has been interned.
    pub fn id_of(&self, key: &str) -> Option<TableId> {
        self.ids.get(key).copied()
    }

    /// The key behind `id`, if any.
    pub fn name(&self, id: TableId) -> Option<&str> {
        self.names.get(id.index()).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}

/// A set of table ids, stored as a bitset.
///
/// Grows on demand, so it covers any table count; in practice a query
/// touches a handful of relations and the whole set is one or two
/// words.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TableSet {
    words: Vec<u64>,
}

impl TableSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Build a set from ids.
    pub fn from_ids(ids: impl IntoIterator<Item = TableId>) -> Self {
        let mut set = Self::new();
        for id in ids {
            set.insert(id);
        }
        set
    }

    pub fn insert(&mut self, id: TableId) {
        let word = id.index() / 64;
        if word >= self.words.len() {
            self.words.resize(word + 1, 0);
        }
        self.words[word] |= 1u64 << (id.raw() % 64);
    }

    pub fn contains(&self, id: TableId) -> bool {
        let word = id.index() / 64;
        self.words
            .get(word)
            .is_some_and(|bits| bits & (1u64 << (id.raw() % 64)) != 0)
    }

    pub fn is_empty(&self) -> bool {
        self.words.iter().all(|&w| w == 0)
    }

    /// Number of ids in the set.
    pub fn len(&self) -> usize {
        self.words.iter().map(|w| w.count_ones() as usize).sum()
    }

    /// Add every id of `other` to this set.
    pub fn union_with(&mut self, other: &TableSet) {
        if other.words.len() > self.words.len() {
            self.words.resize(other.words.len(), 0);
        }
        for (mine, theirs) in self.words.iter_mut().zip(&other.words) {
            *mine |= *theirs;
        }
    }

    /// True iff every id in this set is also in `other`.
    pub fn is_subset(&self, other: &TableSet) -> bool {
        let common = self.words.len().min(other.words.len());
        let outside = self.words[..common]
            .iter()
            .zip(&other.words[..common])
            .any(|(mine, theirs)| mine & !theirs != 0);
        if outside {
            return false;
        }
        // words past other's length are implicitly all-zero in `other`
        self.words[common..].iter().all(|&w| w == 0)
    }

    /// Iterate the ids in ascending order.
    pub fn iter(&self) -> impl Iterator<Item = TableId> + '_ {
        self.words.iter().enumerate().flat_map(|(word, bits)| {
            let base = (word * 64) as u32;
            (0u32..64)
                .filter(move |bit| bits & (1u64 << *bit) != 0)
                .map(move |bit| TableId::new(base + bit))
        })
    }
}

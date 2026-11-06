//! Typed dense ids shared across the optimizer.
//!
//! The C++ predecessor of this project used PMR arenas with raw pointers.
//! The Rust translation is `Vec` arenas indexed by these cheap `Copy`
//! newtypes: same O(1) access, same bump-style allocation (`Vec::push`),
//! none of the lifetime plumbing. `u32` because a memo with more than four
//! billion objects is not a memo, it is an incident report.

use std::fmt;

/// Index of an equivalence group (a set of logically equivalent
/// expressions) in the memo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct GroupId(u32);

impl GroupId {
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

impl fmt::Display for GroupId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "G{}", self.0)
    }
}

/// Index of an expression node in the query's expression pool.
///
/// Expressions are interned once per query: equal structures share one
/// id, so an operator can reference its predicate by a 4-byte handle
/// instead of cloning a tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize)]
pub struct ExprId(u32);

impl ExprId {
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

impl fmt::Display for ExprId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "X{}", self.0)
    }
}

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

/// Index of a memo member — db3's `Group::Member` (operator + child
/// groups), one entry of the members arena.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MemberId(u32);

impl MemberId {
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

impl fmt::Display for MemberId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "M{}", self.0)
    }
}

//! Static, per-query metadata.
//!
//! The catalog is built once before the memo exists and is then read
//! only. It holds relation identities today; column types, statistics
//! and indexes will land here too, which is why it stays separate from
//! the dynamic interning pools and from the search space.

pub mod catalog;

pub use catalog::Catalog;

//! Dense-id interning: identity keys in, ids out.
//!
//! Both pools share one shape: a `Vec` indexed by id plus a
//! `HashMap<identity key, id>`. They differ only in where the key comes
//! from — the producer supplies relation keys, structure supplies
//! expression keys.

pub mod expr_pool;
pub mod table;

pub use expr_pool::ExprPool;
pub use table::{TableRegistry, TableSet};

//! The input boundary: JSON plan -> bound plan -> memo.
//!
//! `lower` turns the serde-facing plan (inline expressions, relation
//! keys) into the bound form (expression ids, table ids); `register`
//! inserts the bound tree into the memo. The serde types themselves
//! live in `crate::plan::json`.

pub mod lower;
pub mod register;

pub use lower::{build, lower_expr, lower_plan};
pub use register::{register, validate};

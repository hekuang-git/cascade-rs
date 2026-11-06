//! # cascades-rs
//!
//! A Cascades-style query optimizer.
//!
//! Pipeline: a JSON logical plan is parsed into [`plan::PlanNode`]s, bound
//! into a `Memo` of equivalence groups, rewritten by `Rule`s driven by a
//! task `Scheduler` (single-threaded first, then work-stealing
//! multi-threaded), and finally the cheapest physical plan is extracted
//! back to JSON.
//!
//! Build order (see README): plan types -> memo -> register -> rules ->
//! optimizer -> scheduler -> workers -> extractor.

pub mod catalog;
pub mod context;
pub mod error;
pub mod expr_pool;
pub mod id;
pub mod lower;
pub mod memo;
pub mod plan;
pub mod register;
pub mod rule;
pub mod table;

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

pub mod context;
pub mod cost;
pub mod error;
pub mod id;
pub mod input;
pub mod memo;
pub mod meta;
pub mod optimizer;
pub mod plan;
pub mod pools;
pub mod property;
pub mod rule;

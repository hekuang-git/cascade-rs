//! Physical (implementable) operators.
//!
//! # TODO: Step 1 — implement per this contract
//!
//! ```text
//! #[serde(tag = "op", rename_all = "snake_case")]
//! enum PhysicalOp {
//!     SeqScan  { table: String },             // {"op":"seq_scan","table":"t1"}
//!     Filter   { predicate: Expr },     // residual filters that survived pushdown
//!     HashJoin { join_type: JoinType },       // ALWAYS builds on its LEFT child — choosing
//!                                              // the build side is JoinCommute's job, which is
//!                                              // the whole point of this demo
//!     NestedLoopJoin { join_type: JoinType }, // fallback for non-equi joins
//! }
//! ```
//!
//! Notes:
//! - Same derives as `LogicOp`; import `JoinType` / `Expr` from
//!   the sibling modules (`logic`, `expr`).
//! - Placeholder stubs below, to be replaced.

/// TODO: physical operators — see the contract above.
#[derive(Debug, Clone, PartialEq)]
pub enum PhysicalOp {}

//! The Cascades search engine.
//!
//! This module owns the search policy rather than the search space
//! itself: the optimizer driver, physical properties/requests, and cost
//! models. The memo (groups/members) is data; these are what drive it.
//! The scheduler, workers and extractor will join this module as they
//! are built.

pub mod cost;
pub mod optimizer;
pub mod property;

pub use cost::{Cost, CostModel, TrivialCostModel};
pub use optimizer::Optimizer;
pub use property::{PhysicalProperties, Request};

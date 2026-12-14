//! The Cascades search engine.
//!
//! This module owns the search policy rather than the search space
//! itself: the optimizer driver, physical properties/requests, cost
//! models, and the scheduler's request/candidate state. The memo
//! (groups/members) is data; these are what drive it. The workers and
//! extractor will join this module as they are built.

pub mod cost;
pub mod optimizer;
pub mod property;
pub mod scheduler;

pub use cost::{Cost, CostModel, TrivialCostModel};
pub use optimizer::Optimizer;
pub use property::{PhysicPropertyRules, PhysicalProperties, Request};
pub use scheduler::{
    Candidate, CandidateStatus, GroupRequestPhase, RequestKey, RequestNode, Scheduler,
};

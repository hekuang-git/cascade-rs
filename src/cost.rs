//! Costs and cost models.
//!
//! The cost model is pluggable so the search engine stays independent of
//! the numbers. [`TrivialCostModel`] is a placeholder: it distinguishes
//! operator kinds and sums child costs. Cardinality-aware costing is a
//! later step.

use crate::plan::PhysicOp;

/// A comparable cost; lower is better.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Cost(u64);

impl Cost {
    /// Zero cost.
    pub const ZERO: Cost = Cost(0);

    /// Wrap a raw cost.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The raw cost.
    pub const fn raw(self) -> u64 {
        self.0
    }
}

impl std::ops::Add for Cost {
    type Output = Cost;

    fn add(self, rhs: Cost) -> Cost {
        Cost(self.0 + rhs.0)
    }
}

/// Cost of a physical operator given the best costs of its children.
pub trait CostModel {
    fn cost(&self, operator: &PhysicOp, child_costs: &[Cost]) -> Cost;
}

/// Placeholder weights: scans, filters and projections cost 1, hash
/// joins 2, nested-loop joins 3, plus the sum of child costs.
#[derive(Debug, Clone, Copy, Default)]
pub struct TrivialCostModel;

impl CostModel for TrivialCostModel {
    fn cost(&self, operator: &PhysicOp, child_costs: &[Cost]) -> Cost {
        let own = match operator {
            PhysicOp::HashJoin { .. } => 2,
            PhysicOp::NestedLoopJoin { .. } => 3,
            _ => 1,
        };
        Cost(own + child_costs.iter().map(|cost| cost.raw()).sum::<u64>())
    }
}

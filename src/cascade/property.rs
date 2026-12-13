//! Physical properties and property requests.
//!
//! A physical member *provides* properties (sortedness, partitioning,
//! ...) and a parent *requests* what it needs from a child. This step
//! only needs the empty property set: every member provides it and the
//! default request is satisfied by everything.
//!
//! The seam exists now so the optimizer and the Step-6/7 tasks are keyed
//! by `(group, request)` from the start. Real properties and enforcers
//! are a later step.
//!
//! Physics also declare the requests they impose on their children. The
//! cost pass dispatches those top-down before it costs a member
//! bottom-up, so a child group is never assumed to be already resolved.
//!
//! The methods live on [`PhysicPropertyRules`], implemented for
//! [`PhysicOp`] here rather than in the plan layer: the property
//! vocabulary belongs to the optimizer, and `plan` stays independent of
//! it. Callers opt in by importing the trait.

use crate::plan::PhysicOp;

/// Properties a physical member provides. Empty for now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct PhysicalProperties;

/// Properties a parent requires from a child. Empty for now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Request;

impl PhysicalProperties {
    /// Whether these provided properties satisfy `request`. Always true
    /// while the property set is empty.
    pub fn satisfies(&self, _request: Request) -> bool {
        true
    }
}

impl Request {
    /// The empty request: every member satisfies it.
    pub fn default_request() -> Self {
        Self
    }
}

/// Optimizer-side property hooks for physic operators.
///
/// This is an extension trait rather than an inherent impl: `PhysicOp`
/// is a plan type, while the property vocabulary and child-request
/// mapping are search policy. Keeping the trait here makes that
/// dependency explicit and lets callers opt in with a `use`.
pub trait PhysicPropertyRules {
    /// Properties this operator provides. Empty for now: every operator
    /// provides the empty property set, which satisfies the default
    /// request.
    fn properties(&self) -> PhysicalProperties;

    /// Requests this operator imposes on its children, one per child.
    /// Every child gets the default request for now; real property
    /// mapping (sortedness, distribution) comes with the property step.
    ///
    /// If an operator ever has more than one way to decompose a parent
    /// request, this becomes an alternatives list on the member rather
    /// than several members: the memo key would dedup otherwise
    /// identical operators anyway.
    fn child_requests(&self, request: Request) -> Vec<Request>;
}

impl PhysicPropertyRules for PhysicOp {
    fn properties(&self) -> PhysicalProperties {
        PhysicalProperties
    }

    fn child_requests(&self, _request: Request) -> Vec<Request> {
        vec![Request::default_request(); self.expected_child_count()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::id::TableId;
    use crate::plan::JoinType;

    #[test]
    fn extension_trait_exposes_properties_and_child_requests() {
        let operator = PhysicOp::seq_scan(TableId::new(0));
        let request = Request::default_request();

        assert!(operator.properties().satisfies(request));
        assert!(operator.child_requests(request).is_empty());

        let join = PhysicOp::hash_join(JoinType::Inner, Vec::new());
        assert_eq!(join.child_requests(request).len(), 2);
    }
}

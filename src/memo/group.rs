//! One equivalence class of the memo.

use std::collections::HashMap;

use crate::cascade::Cost;
use crate::cascade::Request;
use crate::id::{GroupId, MemberId};

/// The cheapest physic member for one property request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Best {
    pub member: MemberId,
    pub cost: Cost,
}

/// Where a group is in the search pipeline.
///
/// The phase only moves forward. Once a group is `Explored`, adding a
/// new logic member is rejected: the logical closure is final. Physic
/// members (implementation twins and later enforcers) may still be added
/// after implementation, because they do not change the logic closure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GroupPhase {
    /// No rule has run for this group yet.
    #[default]
    Unexplored,
    /// Exploration rules are running.
    Exploring,
    /// Logical alternatives are closed.
    Explored,
    /// Implementation rules are running.
    Implementing,
    /// Implementation rules have run for every logic member.
    Implemented,
}

/// One equivalence class: members whose operator + child groups are
/// logically interchangeable. Born holding its first member — there is
/// no empty group (see the memo module docs).
#[derive(Debug, Clone)]
pub struct Group {
    pub id: GroupId,
    pub members: Vec<MemberId>,
    /// Best physic member per request, filled by the optimizer's cost pass.
    pub best: HashMap<Request, Best>,
    /// Search pipeline state, advanced by the optimizer.
    pub phase: GroupPhase,
}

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

/// One equivalence class: members whose operator + child groups are
/// logically interchangeable. Born holding its first member — there is
/// no empty group (see the memo module docs).
#[derive(Debug, Clone)]
pub struct Group {
    pub id: GroupId,
    pub members: Vec<MemberId>,
    /// Best physic member per request, filled by the optimizer's cost pass.
    pub best: HashMap<Request, Best>,
}

//! One member of a memo group.

use crate::id::{GroupId, MemberId};
use crate::plan::Operator;

/// One member of a group: an operator payload plus the child groups it
/// consumes, left to right.
#[derive(Debug, Clone)]
pub struct Member {
    pub id: MemberId,
    pub group: GroupId,
    pub operator: Operator,
    pub children: Vec<GroupId>,
}

//! One equivalence class of the memo.

use crate::id::{GroupId, MemberId};

/// One equivalence class: members whose operator + child groups are
/// logically interchangeable. Born holding its first member — there is
/// no empty group (see the memo module docs).
#[derive(Debug, Clone)]
pub struct Group {
    pub id: GroupId,
    pub members: Vec<MemberId>,
}

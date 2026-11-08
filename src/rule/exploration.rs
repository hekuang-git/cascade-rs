//! Exploration rules: logic members gain logic alternatives.

use crate::error::OptimizerError;
use crate::id::MemberId;
use crate::memo::Memo;
use crate::memo::Operator;
use crate::plan::{JoinOp, LogicOp};
use crate::rule::{Rule, RuleKind};

/// Swap the children of an inner join.
pub struct JoinCommute;

impl Rule for JoinCommute {
    fn name(&self) -> &'static str {
        "JoinCommute"
    }

    fn kind(&self) -> RuleKind {
        RuleKind::Exploration
    }

    fn matches(&self, memo: &Memo, member: MemberId) -> bool {
        matches!(
            &memo.member(member).operator,
            Operator::Logic(LogicOp::Join(_))
        )
    }

    fn apply(&self, memo: &mut Memo, member: MemberId) -> Result<bool, OptimizerError> {
        // exploration means SAME group: the mirror is an alternative of
        // the original, not a new equivalence class (insert_group would
        // be wrong here)
        let (group, operator, children) = {
            let m = memo.member(member);
            (m.group, m.operator.clone(), m.children.clone())
        };
        let Operator::Logic(LogicOp::Join(join_op)) = &operator else {
            return Ok(false);
        };
        let mirror_op = LogicOp::Join(JoinOp {
            join_type: join_op.join_type,
            predicate: join_op.predicate,
        });
        let mirrored = vec![children[1], children[0]];
        Ok(memo
            .add_member(group, Operator::Logic(mirror_op), mirrored)?
            .is_new())
    }
}

/// Push single-side filter conjuncts below a join.
pub struct FilterPushdown;

impl Rule for FilterPushdown {
    fn name(&self) -> &'static str {
        "FilterPushdown"
    }

    fn kind(&self) -> RuleKind {
        RuleKind::Exploration
    }

    fn matches(&self, memo: &Memo, member: MemberId) -> bool {
        matches!(
            &memo.member(member).operator,
            Operator::Logic(LogicOp::Filter(_))
        )
    }

    fn apply(&self, memo: &mut Memo, id: MemberId) -> Result<bool, OptimizerError> {
        // TODO: split conjuncts on AND, classify each by its referenced
        // table set against each side's reachable scan tables, push
        // non-empty single-side subsets through memo.insert_group as
        // wrapper filter groups, add the re-pointed join member. Mixed
        // or empty conjuncts stay above; the original filter member is
        // kept.
        let member = memo.member(id);
        let logic = member
            .operator
            .as_logic()
            .ok_or(OptimizerError::InvalidMember(
                "Expected logic operator".into(),
            ))?;
        let LogicOp::Filter(filter) = logic else {
            return Ok(false);
        };
        let predicate = &filter.predicate;

        Ok(false)
    }
}

//! Implementation rules: logic members gain physical twins.

use crate::error::OptimizerError;
use crate::id::MemberId;
use crate::memo::Memo;
use crate::plan::{LogicOp, Operator, PhysicalOp};
use crate::rule::{Rule, RuleKind};

/// 1:1 physical twins for scan/filter/project.
pub struct TrivialImplementation;

impl Rule for TrivialImplementation {
    fn name(&self) -> &'static str {
        "TrivialImplementation"
    }

    fn kind(&self) -> RuleKind {
        RuleKind::Implementation
    }

    fn matches(&self, memo: &Memo, member: MemberId) -> bool {
        matches!(
            &memo.member(member).operator,
            Operator::Logic(LogicOp::Scan(_) | LogicOp::Filter(_) | LogicOp::Project(_))
        )
    }

    fn apply(&self, memo: &mut Memo, member: MemberId) -> Result<bool, OptimizerError> {
        let (group, children) = {
            let m = memo.member(member);
            (m.group, m.children.clone())
        };
        let twin = match &memo.member(member).operator {
            Operator::Logic(LogicOp::Scan(scan)) => {
                Operator::physical(PhysicalOp::seq_scan(scan.table.as_str()))
            }
            Operator::Logic(LogicOp::Filter(filter)) => {
                Operator::physical(PhysicalOp::filter(filter.predicate.clone()))
            }
            Operator::Logic(LogicOp::Project(project)) => {
                Operator::physical(PhysicalOp::project(project.outputs.clone()))
            }
            _ => return Ok(false),
        };
        Ok(memo.add_member(group, twin, children)?.is_new())
    }
}

/// Logic join → physical hash join.
pub struct JoinToHashJoin;

impl Rule for JoinToHashJoin {
    fn name(&self) -> &'static str {
        "JoinToHashJoin"
    }

    fn kind(&self) -> RuleKind {
        RuleKind::Implementation
    }

    fn matches(&self, memo: &Memo, member: MemberId) -> bool {
        matches!(
            &memo.member(member).operator,
            Operator::Logic(LogicOp::Join(_))
        )
    }

    fn apply(&self, memo: &mut Memo, member: MemberId) -> Result<bool, OptimizerError> {
        // TODO: clone the join's join_type + predicate into a
        // Physical(PhysicalOp::HashJoin { .. }) and add_member it into
        // the SAME group (TrivialImplementation above shows the shape).
        let join = match &memo.member(member).operator {
            Operator::Logic(LogicOp::Join(join)) => join,
            _ => return Ok(false),
        };

        let physic = Operator::physical(PhysicalOp::hash_join(
            join.join_type,
            join.predicate.clone(),
        ));
        let children = memo.member(member).children.clone();
        Ok(memo
            .add_member(memo.member(member).group, physic, children)?
            .is_new())
    }
}

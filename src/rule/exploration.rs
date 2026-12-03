//! Exploration rules: logic members gain logic alternatives.

use crate::error::OptimizerError;
use crate::id::{ExprId, GroupId, MemberId};
use crate::memo::Memo;
use crate::memo::Operator;
use crate::plan::{JoinType, LogicOp};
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
        if join_op.join_type != JoinType::Inner {
            return Ok(false);
        }
        let mirror_op = LogicOp::join(join_op.join_type, join_op.conjuncts.clone());

        let mirrored = vec![children[1], children[0]];
        Ok(memo
            .add_member(group, Operator::Logic(mirror_op), mirrored)?
            .is_new())
    }
}

/// Push single-side filter conjuncts below a join.
///
/// Policy: every conjunct that can go to exactly one side is pushed.
/// The rule does not enumerate alternatives that keep a pushable
/// conjunct above the join; the original filter member already
/// represents "push none". Partial subsets are left as a cost-model
/// experiment.
pub struct FilterPushdown;

impl Rule for FilterPushdown {
    fn name(&self) -> &'static str {
        "FilterPushdown"
    }

    fn kind(&self) -> RuleKind {
        RuleKind::Exploration
    }

    fn matches(&self, memo: &Memo, member: MemberId) -> bool {
        let m = memo.member(member);
        let Operator::Logic(LogicOp::Filter(_)) = &m.operator else {
            return false;
        };
        let child = m.children[0];
        memo.group(child).members.iter().any(|&mid| {
            matches!(
                &memo.member(mid).operator,
                Operator::Logic(LogicOp::Join(_))
            )
        })
    }

    fn apply(&self, memo: &mut Memo, id: MemberId) -> Result<bool, OptimizerError> {
        let (filter_group, conjuncts, child_group) = {
            let m = memo.member(id);
            let Operator::Logic(LogicOp::Filter(f)) = &m.operator else {
                return Ok(false);
            };
            (m.group, f.conjuncts.clone(), m.children[0])
        };

        let join_members: Vec<MemberId> = memo
            .group(child_group)
            .members
            .iter()
            .copied()
            .filter(|&mid| {
                matches!(
                    &memo.member(mid).operator,
                    Operator::Logic(LogicOp::Join(_))
                )
            })
            .collect();
        let mut grew = false;

        for join_member in join_members {
            let (children, op) = {
                let m = memo.member(join_member);
                (m.children.clone(), m.operator.clone())
            };
            let join_logic = op
                .as_logic()
                .expect("join member carries a logic operator")
                .clone();
            let LogicOp::Join(join_op) = &join_logic else {
                continue;
            };
            if join_op.join_type != JoinType::Inner {
                continue;
            }

            let (left, right) = (children[0], children[1]);
            let (left_tables, right_tables) = (memo.tables_of(left), memo.tables_of(right));

            // Classification only — this loop never creates groups or
            // members. Each non-empty side subset becomes ONE FilterOp in
            // push_filter_to_side, and the unpushed list becomes ONE
            // FilterOp in keep_unpushed_above; never a filter chain.
            //
            // EXPERIMENT: all pushable conjuncts are pushed at once.
            // Partial subsets (push some, keep the rest above) are not
            // enumerated; the original member covers "push none".
            let mut push_left = Vec::new();
            let mut push_right = Vec::new();
            let mut unpushed = Vec::new();
            for &conjunct in &conjuncts {
                let used = memo.exprs().table_refs(conjunct);
                if used.is_empty() {
                    unpushed.push(conjunct);
                } else if used.is_subset(&left_tables) && !used.is_subset(&right_tables) {
                    push_left.push(conjunct);
                } else if used.is_subset(&right_tables) && !used.is_subset(&left_tables) {
                    push_right.push(conjunct);
                } else {
                    // not pushable to exactly one side: keep it above
                    unpushed.push(conjunct);
                }
            }
            if push_left.is_empty() && push_right.is_empty() {
                continue;
            }

            let left_side = push_filter_to_side(memo, push_left, left, &mut grew)?;
            let right_side = push_filter_to_side(memo, push_right, right, &mut grew)?;
            if unpushed.is_empty() {
                let insertion = memo.add_member(filter_group, op, vec![left_side, right_side])?;
                grew |= insertion.is_new();
            } else {
                grew |= keep_unpushed_above(
                    memo,
                    filter_group,
                    join_logic,
                    left_side,
                    right_side,
                    unpushed,
                )?;
            }
        }

        Ok(grew)
    }
}

/// Push a non-empty conjunct list below `side`: one FilterOp, one group.
fn push_filter_to_side(
    memo: &mut Memo,
    conjuncts: Vec<ExprId>,
    side: GroupId,
    grew: &mut bool,
) -> Result<GroupId, OptimizerError> {
    if conjuncts.is_empty() {
        return Ok(side);
    }
    let (group, insertion) = memo.insert_group(LogicOp::filter(conjuncts), vec![side])?;
    *grew |= insertion.is_new();
    Ok(group)
}

/// Rebuild the filtered result when some conjuncts cannot be pushed.
///
/// The rewritten join is not equivalent to the filtered result (the
/// unpushed conjuncts are missing), so it gets a group of its own; the
/// unpushed list becomes one FilterOp in the original filter group.
fn keep_unpushed_above(
    memo: &mut Memo,
    filter_group: GroupId,
    join: LogicOp,
    left_side: GroupId,
    right_side: GroupId,
    unpushed: Vec<ExprId>,
) -> Result<bool, OptimizerError> {
    let (join_group, join_insertion) = memo.insert_group(join, vec![left_side, right_side])?;
    let member_insertion = memo.add_member(
        filter_group,
        Operator::logic(LogicOp::filter(unpushed)),
        vec![join_group],
    )?;
    Ok(join_insertion.is_new() | member_insertion.is_new())
}

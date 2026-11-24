//! Exploration rules: logic members gain logic alternatives.

use crate::error::OptimizerError;
use crate::id::{ExprId, GroupId, MemberId};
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
        let (filter_group, predicate, child_group) = {
            let m = memo.member(id);
            let Operator::Logic(LogicOp::Filter(f)) = &m.operator else {
                return Ok(false);
            };
            (m.group, f.predicate, m.children[0])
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
        let conjuncts = memo.exprs().conjuncts(predicate);
        let mut grew = false;

        for join_member in join_members {
            let (children, op) = {
                let m = memo.member(join_member);
                (m.children.clone(), m.operator.clone())
            };
            let (left, right) = (children[0], children[1]);
            let (left_tables, right_tables) = (memo.tables_of(left), memo.tables_of(right));

            let mut push_left = Vec::new();
            let mut push_right = Vec::new();
            let mut residual = Vec::new();
            for &conjunct in &conjuncts {
                let refs = memo.exprs().table_refs(conjunct);
                if refs.is_empty() {
                    residual.push(conjunct);
                } else if refs.is_subset(&left_tables) && !refs.is_subset(&right_tables) {
                    push_left.push(conjunct);
                } else if refs.is_subset(&right_tables) && !refs.is_subset(&left_tables) {
                    push_right.push(conjunct);
                } else {
                    residual.push(conjunct);
                }
            }
            if push_left.is_empty() && push_right.is_empty() {
                continue;
            }

            let left_side = wrap(memo, &push_left, left, &mut grew)?;
            let right_side = wrap(memo, &push_right, right, &mut grew)?;
            if residual.is_empty() {
                let insertion = memo.add_member(filter_group, op, vec![left_side, right_side])?;
                grew |= insertion.is_new();
            } else {
                let join_logic = op
                    .as_logic()
                    .expect("join member carries a logic operator")
                    .clone();
                grew |= keep_residual_above(
                    memo,
                    filter_group,
                    join_logic,
                    left_side,
                    right_side,
                    &residual,
                )?;
            }
        }

        Ok(grew)
    }
}

fn wrap(
    memo: &mut Memo,
    conjuncts: &[ExprId],
    side: GroupId,
    grew: &mut bool,
) -> Result<GroupId, OptimizerError> {
    let mut current = side;
    for &conjunct in conjuncts.iter().rev() {
        let (group, insertion) = memo.insert_group(LogicOp::filter(conjunct), vec![current])?;
        *grew |= insertion.is_new();
        current = group;
    }
    Ok(current)
}

/// Rebuild the filtered result when some conjuncts cannot be pushed.
///
/// The rewritten join is NOT equivalent to the filtered result (the
/// residual predicates are missing), so it must not become a member of
/// `filter_group`. Instead:
///
/// 1. put the rewritten join in a group of its own
///    (`insert_group(join, vec![left_side, right_side])`);
/// 2. chain the residual conjuncts as filter groups above that join —
///    every conjunct but the outermost through `insert_group`;
/// 3. add the outermost residual filter as a member of `filter_group`,
///    with the previously built group as its child.
///
/// TODO: implement (Koren). Returns whether anything new was inserted.
fn keep_residual_above(
    memo: &mut Memo,
    filter_group: GroupId,
    join: LogicOp,
    left_side: GroupId,
    right_side: GroupId,
    residual: &[ExprId],
) -> Result<bool, OptimizerError> {
    let _ = (memo, filter_group, join, left_side, right_side, residual);
    todo!("keep residual conjuncts above the pushed join")
}

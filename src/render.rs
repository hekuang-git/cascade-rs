//! Human-readable rendering for tests and assertion messages.
//!
//! Rendering is diagnostics, not search state: it walks the memo, the
//! expression pool and the catalog to turn ids back into names, but it
//! never mutates or caches anything. Keeping it here leaves `memo` with
//! only the search space and `pools` with only interning.

use crate::id::{ExprId, GroupId};
use crate::memo::Memo;
use crate::plan::{Expr, LogicOp, Operator, PhysicOp};

/// Render `id` as a compact s-expression with relation names.
pub fn expr(memo: &Memo, id: ExprId) -> String {
    match memo.expr(id) {
        Expr::Column(column) => format!(
            "{}.{}",
            memo.tables().name(column.table).unwrap_or("?"),
            column.name
        ),
        Expr::Literal(literal) => literal.value.to_string(),
        Expr::Binary(binary) => format!(
            "({} {} {})",
            format!("{:?}", binary.kind).to_lowercase(),
            expr(memo, binary.left),
            expr(memo, binary.right)
        ),
    }
}

fn conjuncts(memo: &Memo, ids: &[ExprId]) -> String {
    if ids.is_empty() {
        return "true".to_string();
    }
    ids.iter()
        .map(|&id| expr(memo, id))
        .collect::<Vec<_>>()
        .join(" AND ")
}

fn operator(memo: &Memo, operator: &Operator) -> String {
    match operator {
        Operator::Logic(LogicOp::Scan(scan)) => {
            format!("scan({})", memo.tables().name(scan.table).unwrap_or("?"))
        }
        Operator::Logic(LogicOp::Filter(filter)) => {
            format!("filter({})", conjuncts(memo, &filter.conjuncts))
        }
        Operator::Logic(LogicOp::Project(project)) => format!(
            "project[{}]",
            project
                .outputs
                .iter()
                .map(|&id| expr(memo, id))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Operator::Logic(LogicOp::Join(join)) => format!(
            "join({:?}, {})",
            join.join_type,
            conjuncts(memo, &join.conjuncts)
        ),
        Operator::Physic(PhysicOp::SeqScan { table }) => {
            format!("seq_scan({})", memo.tables().name(*table).unwrap_or("?"))
        }
        Operator::Physic(PhysicOp::Filter { conjuncts: ids }) => {
            format!("physic_filter({})", conjuncts(memo, ids))
        }
        Operator::Physic(PhysicOp::HashJoin {
            join_type,
            conjuncts: ids,
        }) => format!("hash_join({join_type:?}, {})", conjuncts(memo, ids)),
        Operator::Physic(PhysicOp::NestedLoopJoin {
            join_type,
            conjuncts: ids,
        }) => format!("nested_loop_join({join_type:?}, {})", conjuncts(memo, ids)),
        Operator::Physic(PhysicOp::Project { outputs }) => format!(
            "physic_project[{}]",
            outputs
                .iter()
                .map(|&id| expr(memo, id))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

/// A human-readable dump of every group and member, with predicates
/// resolved through the pool. Useful in assertion messages.
pub fn dump(memo: &Memo) -> String {
    let mut out = String::new();
    for index in 0..memo.group_count() {
        let group = memo.group(GroupId::new(index as u32));
        out.push_str(&format!("G{index}:\n"));
        for &member_id in &group.members {
            let member = memo.member(member_id);
            let children: Vec<String> = member.children.iter().map(ToString::to_string).collect();
            out.push_str(&format!(
                "  M{}: {}  children=[{}]\n",
                member_id.raw(),
                operator(memo, &member.operator),
                children.join(", ")
            ));
        }
    }
    out
}

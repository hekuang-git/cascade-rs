//! Step 1 acceptance tests: JSON <-> plan tree.
//!
//! Intentionally RED until the plan types in
//! `src/plan/{scalar,logical,physical}.rs` are implemented per the
//! contracts in those file headers. Make them green, then commit.

use cascades_rs::plan::{BinaryKind, ColumnExpr, Expr, JoinType, LogicOp, PhysicalOp, PlanNode};

const JOIN_PLAN: &str = r#"
{
  "op": "join",
  "join_type": "inner",
  "predicate": {
    "type": "binary",
    "kind": "eq",
    "left":  { "type": "column", "table": "t1", "name": "id" },
    "right": { "type": "column", "table": "t2", "name": "t1_id" }
  },
  "children": [
    {
      "op": "filter",
      "predicate": {
        "type": "binary",
        "kind": "gt",
        "left":  { "type": "column", "table": "t1", "name": "age" },
        "right": { "type": "literal", "value": 18 }
      },
      "children": [ { "op": "scan", "table": "t1" } ]
    },
    { "op": "scan", "table": "t2" }
  ]
}
"#;

#[test]
fn parse_and_inspect_join_plan() {
    let plan: PlanNode<LogicOp> = serde_json::from_str(JOIN_PLAN).expect("valid plan json");

    let LogicOp::Join(join_op) = &plan.op else {
        panic!("not join");
    };

    let join_type = &join_op.join_type;
    let _predicate = &join_op.predicate;

    assert_eq!(*join_type, JoinType::Inner);
    assert_eq!(plan.children.len(), 2);

    let LogicOp::Filter { .. } = &plan.children[0].op else {
        panic!("first child should be a filter");
    };
    let LogicOp::Scan(scan_op) = &plan.children[0].children[0].op else {
        panic!("filter input should be a scan");
    };
    let table = &scan_op.table;
    assert_eq!(table, "t1");
}

#[test]
fn predicate_structure_is_typed() {
    let plan: PlanNode<LogicOp> = serde_json::from_str(JOIN_PLAN).unwrap();
    let LogicOp::Join(join_op) = &plan.op else {
        panic!("not join");
    };

    let predicate = &join_op.predicate;

    let Expr::Binary(binary) = &predicate else {
        panic!("join predicate should be a binary expr");
    };
    assert_eq!(binary.kind, BinaryKind::Eq);
    assert!(matches!(&*binary.left,
        Expr::Column(ColumnExpr { table, name }) if table == "t1" && name == "id"));
    assert!(matches!(&*binary.right,
        Expr::Column(ColumnExpr { table, name }) if table == "t2" && name == "t1_id"));
}

#[test]
fn logical_plan_round_trips() {
    let plan: PlanNode<LogicOp> = serde_json::from_str(JOIN_PLAN).unwrap();
    let json = serde_json::to_string(&plan).unwrap();
    let back: PlanNode<LogicOp> = serde_json::from_str(&json).unwrap();
    assert_eq!(plan, back);
}

#[test]
fn scan_children_default_to_empty() {
    let node: PlanNode<LogicOp> =
        serde_json::from_str(r#"{ "op": "scan", "table": "t" }"#).unwrap();
    assert!(node.children.is_empty());
    // Serializing it back must not invent a "children" key.
    let json = serde_json::to_value(&node).unwrap();
    assert!(json.get("children").is_none());
}

#[test]
fn physical_op_rejected_as_logical() {
    // "seq_scan" is physical; it must not parse as a *logical* plan.
    let result = serde_json::from_str::<PlanNode<LogicOp>>(r#"{ "op": "seq_scan", "table": "t" }"#);
    assert!(result.is_err());
}

#[test]
fn physical_plan_round_trips() {
    let json = r#"
    {
      "op": "hash_join",
      "join_type": "inner",
      "predicate": { "type": "literal", "value": true },
      "children": [
        { "op": "seq_scan", "table": "t1" },
        {
          "op": "filter",
          "predicate": { "type": "literal", "value": true },
          "children": [ { "op": "seq_scan", "table": "t2" } ]
        }
      ]
    }"#;
    let plan: PlanNode<PhysicalOp> = serde_json::from_str(json).unwrap();
    assert!(matches!(
        plan.op,
        PhysicalOp::HashJoin {
            join_type: JoinType::Inner,
            ..
        }
    ));
    assert_eq!(plan.children.len(), 2);

    let back: PlanNode<PhysicalOp> =
        serde_json::from_str(&serde_json::to_string(&plan).unwrap()).unwrap();
    assert_eq!(plan, back);
}

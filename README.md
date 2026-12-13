# cascades-rs

**A Cascades-style query optimizer in Rust with a concurrent, work-stealing
exploration engine — built to be inspected, not just run.**

JSON logical plan in, memo-native search over alternatives, cheapest physical
plan out. No SQL parser, no executor: the project starts after the binder and
focuses on the optimizer itself.

## Why this exists

Most small optimizers are rule pipelines: rewrite the tree once and accept the
first plan that falls out. A Cascades optimizer instead keeps every alternative
in a memo and lets the cost model decide. cascades-rs takes that further in two
directions:

- **Concurrent exploration.** The search is expressed as a task graph
  (Orca-style), so independent groups explore on multiple threads with work
  stealing instead of a single topology-sorted pass.
- **Diagnosable decisions.** Choosing a plan is a chain: which alternatives
  exist, how they were estimated, how costs compared. The engine is designed to
  expose that chain, so a bad plan can be attributed to search coverage,
  estimation error or the cost model instead of being guessed at.

## Architecture

```
JSON plan ──serde──▶ JSON layer (inline expressions, relation keys)
               │
               │ lower: intern names and expressions
               ▼
        bound plan (ExprId / TableId everywhere)
               │ register
               ▼
        Memo: groups ↔ members, structural dedup
               │ rules (exploration / implementation)
               ▼
        task scheduler → parallel exploration (work stealing)
               │ cost model
               ▼
        extractor → cheapest physical plan → JSON
```

A group is an equivalence class; a member is one alternative (operator plus
child groups). Rules add members and never mutate them, and termination comes
from structural deduplication: a rewrite that keeps deriving the same member
keeps getting `Existing` back.

## What makes it interesting

1. **Concurrent memo exploration.** Orca-style task scheduling with per-group
   locking and crossbeam-deque work stealing, replacing the topology-sort-driven
   loop of the C++ predecessor. *(in progress)*
2. **Built for optimizer diagnosis.** Enumerate and force plan shapes, trace
   per-node estimates and rejected alternatives, ingest actuals by plan
   fingerprint, and attribute a bad choice to search coverage, estimation error
   or the cost model. *(design goal; see roadmap)*
3. **Memo-native, cost-based rewriting.** Join commutativity, predicate
   pushdown and physical implementation are alternatives in one equivalence
   class, not one-shot mutations; the cost model picks, and structured
   deduplication guarantees termination.
4. **Compiler-grade identity without `unsafe`.** Typed arenas (`GroupId`,
   `MemberId`, `ExprId`, `TableId`) and Merkle-style structural interning
   replace the C++ PMR memo arena — no pointers, no `Rc`/`RefCell`. Plans use
   dense ids behind string-keyed interning maps.

## Status

Implemented: typed plan model and JSON boundary, memo with structural
deduplication, expression interning and lowering, and the rule engine —
`JoinCommute`, `JoinToHashJoin`, `TrivialImplementation`, and
`FilterPushdown` including residual conjuncts. Predicates are stored as
canonical CNF conjunct lists, and 81 active tests cover the current surface.

Build plan: steps 1–5 are complete. Step 6 is being closed out: groups are
explored and implemented on demand, and the cost walk tracks per-request
candidates with admissible lower bounds. The remaining step-6 item is
invalidating a group's phase and best when a logic member is added after a
pass; `tests/step6_invalidation.rs` holds the ignored specs for it. Step 7
is the explicit task scheduler, step 8 adds work-stealing workers, and
step 9 is the extractor that closes the JSON output path.

## Roadmap

- [ ] Step 7: single-threaded task scheduler with dependency counts
- [ ] Step 8: work-stealing workers for parallel exploration
- [ ] Step 9: cost model and cheapest-plan extractor (completing JSON in/out)
- [ ] Typed catalog and pluggable cardinality/cost models
- [ ] Candidate enumeration, plan-shape constraints and decision traces
- [ ] Ground-truth ingestion and automatic blame attribution

## Input contract

The optimizer starts **after the binder**: the JSON is expected to be
semantically valid and already resolved. Two identity rules follow from that
boundary:

- **Relations.** `table` (in scans and column refs) is a *relation key*, unique
  per range instance — alias-qualified (`t1#0`, `t1#1`) when the same table
  appears twice. Equal keys mean the same relation; no name resolution, alias
  handling or scope analysis happens here.
- **Expressions.** Identity is *structural*: `1+3` and `3+1` are different
  expressions, and no algebraic normalization is performed on expression
  trees. **Top-level conjunct lists** of filter and join predicates are
  canonicalized, however: nested `AND`s are flattened, duplicates removed, and
  conjuncts sorted by expression id. So `a AND b` and `b AND a` are the same
  filter/join predicate; this does not reorder anything inside a larger
  expression tree (for example under an `OR`). Memo deduplication inherits
  these rules.

Only arity is validated (scan 0 children, filter/project 1, join 2). Semantic
validity — types, existing columns, valid join conditions — is the producer's
responsibility.

## Example input

```json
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
```

## Build and test

```bash
cargo build
cargo test --no-fail-fast
```

`--no-fail-fast` matters: plain `cargo test` stops at the first failing test
binary and hides the rest of the suite.

## Non-goals

- No SQL parser or name resolution; the input is post-binder JSON.
- No query executor. Actual cardinalities for diagnosis are ingested from
  external execution, keyed by plan fingerprint.
- No `unsafe`, no `anyhow`; errors are a typed `OptimizerError`.

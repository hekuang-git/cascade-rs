# Plan representation notes

This directory holds the two plan representations and the operator
contracts they encode. These notes record decisions that are easy to
misread later, especially the WHERE/ON distinction, the CNF conjunct
lists, and the fact that the expression pool is frozen after lowering.

## Layers

- `json.rs` — the serde boundary: inline expression trees and relation
  keys as strings (`JsonLogicOp`, `JsonPhysicOp`, `JsonExpr`).
- `expr.rs`, `logic.rs`, `physic.rs` — the bound representation the memo
  stores: expressions and relations are dense ids (`ExprId`, `TableId`).
- `operator.rs` — `Operator`, the sum of a logical and a physic
  operator; the payload a memo member stores. It is shared by the memo,
  the rules and extraction, so it lives in the plan layer rather than in
  `memo`.

`input::lower` is the only conversion point between them.

## Filter is a standalone operator

`FilterOp { conjuncts: Vec<ExprId> }` is a full operator with one child.
It is not a filter field attached to other operators. This follows the
Umbra-style model rather than the db3 model, where a join carries its own
filter.

Consequences:

- a predicate exists in exactly two places: `FilterOp.conjuncts`
  (WHERE-level) and `JoinOp.conjuncts` (join condition);
- a rule that pushes filters starts from a `Filter` member;
- pushing a predicate into a scan/project, or absorbing it into a join's
  ON condition, would require constructing a new expression and is not
  something the current rules do.

## Filter and Join store CNF conjunct lists

```rust
pub struct FilterOp { pub conjuncts: Vec<ExprId> }
pub struct JoinOp   { pub join_type: JoinType,
                      pub conjuncts: Vec<ExprId> }
```

A conjunct list is the CNF form of a predicate: every element is an atom
whose root is not a top-level `AND` (it may still contain an `AND` under
an `OR`; that is part of the atom).

Normalization happens at construction (`normalize_conjuncts`): the list
is sorted by `ExprId` and deduplicated. Lowering additionally flattens
top-level `AND`s, so `A AND (B AND C)` becomes `[A, B, C]`. This is a
representation normalization for `AND` (associative, commutative,
idempotent), not an algebraic rewrite; expression trees themselves stay
syntactic (`1+3` and `3+1` are different atoms).

The pool stores atoms only. A conjunct list is a plain `Vec<ExprId>` on
the operator: combining is list concatenation, splitting is iteration,
and no combination node is ever interned during optimization. Equality
between predicates is list equality, with the canonical order making it
independent of input conjunct order.

`JoinOp.conjuncts` is the whole ON condition. Unlike db3 it is not split
into equi-join keys and residual; both live in the same list, and
physical implementation/cost code has to classify them later.

Terminology:

| term | meaning |
|---|---|
| WHERE filter | `FilterOp.conjuncts` |
| ON condition | `JoinOp.conjuncts` |
| key | equi-join part of ON — not represented separately |
| residual | db3's non-key part of ON — not represented separately |
| unpushed | rule-local: conjuncts of a WHERE filter that cannot be pushed and stay above |

`unpushed` is deliberately not called *residual*: it belongs to the
WHERE filter, not to the join's ON condition.

## Predicate pushdown

`FilterPushdown` matches a `Filter` whose child group contains an inner
join member. For each join member it:

1. classifies each conjunct in `filter.conjuncts` by its referenced
   table set against the two sides (`ExprPool::table_refs`,
   `Memo::tables_of`);
2. pushes each non-empty single-side subset below the join as **one**
   `FilterOp` with that subset (`push_filter_to_side`);
3. if nothing is unpushed, adds the rewritten join as an alternative to
   the **filter's** group;
4. otherwise, puts the rewritten join in a group of its own and adds
   **one** `FilterOp` carrying the unpushed subset to the filter's
   group — `Filter(unpushed, Join(Filter(left), right))`.

The rewritten join is an alternative in the filter's group because
`Join(Filter(A,p),B)` is equivalent to `Filter(Join(A,B),p)`, but not to
`Join(A,B)`. The original filter and join members stay untouched.

Only inner joins are handled: for outer joins an ON predicate and a
filter above the join are not equivalent. Conjuncts that reference both
sides (or no relation) are `unpushed` and stay above.

Push policy: every conjunct that can go to exactly one side is pushed.
The rule does not generate alternatives that keep a pushable conjunct
above the join — the original filter member covers the "push none" case,
and partial subsets are left as a cost-model experiment.

The rule never modifies `JoinOp.conjuncts`. Absorbing a WHERE predicate
into ON would mean combining two conjunct lists — which is just
concatenation now, but it changes the join's meaning for outer joins and
is not needed by the current rule set. `Filter` and `Join` lists are
kept separate.

## Identity and immutability

- Expressions are interned once, before the memo exists; ids are dense
  and structural (see `pools/expr_pool.rs`).
- Conjunct lists are canonical (`normalize_conjuncts`), so predicate
  equality is direct list equality.
- Rules receive `&mut Memo` but only a read-only `Arc<PlanContext>`:
  they can add groups and members, but cannot intern expressions. No
  combination node is created during search, which is also why parallel
  exploration needs no lock around the pool.

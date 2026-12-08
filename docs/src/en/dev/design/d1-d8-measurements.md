---
title: 'P0-07 D1–D8 Data Record'
description:
  'Static evidence, reproducible commands, and items pending adjudication for D1–D8 decisions'
---

# P0-07 D1–D8 Data Record

> **Snapshot**: `9676bd31b` (after the P0-04/05/06 commits).
>
> **Boundary**: This round covers static reproduction and verification against existing test
> anchors; no new runtime probes were added, and no production code was changed. The “measure first”
> requirement for D2/D7 still needs real red-state data in a later P0 batch.

## 1. Data Table

| #   | Decision                          | Existing evidence                                                                                                                                                              | Data/Status                                                                                                                           | Pending adjudication                                                                                        |
| --- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| D1  | Whether `Kernel::check` accepts Γ | `Kernel::check` / `LogicSignature` / `Certificate` all have 0 matches under `src/frontend/core/sema`; the `ProofContext` fields are `env/assumptions/dep_graph/budget/dep_env` | The current interface has no Γ; the RFC-027 revision specifies a four-parameter target interface                                      | Revised to accept Γ per the RFC; implementation pending P4                                                  |
| D2  | Numeric width policy              | `MonoType::Int(usize)` / `Float(usize)` exist; P0-04 T1 records that “the width compatibility criterion lets unknown values through”                                           | The specification has been written with width as part of nominal typing; red-state cases are missing                                  | **Yes**: A strict nominal (verification code) + B library, or C current state; add the red state first      |
| D3  | Path merging                      | `FlowSensitiveGamma` has `enter_scope/exit_scope/kill`; there is no join method                                                                                                | Branch exit directly removes facts, with no disjunctive join performed                                                                | **Yes**: disjunctive join by default + path split as a fallback                                             |
| D4  | Phase 1 trust for proof functions | `src/frontend/proof_execution.rs` directly evaluates closed Bool constraints; it returns `RuntimeValue::Bool`                                                                  | Proof functions currently use Bool execution rather than core proof terms                                                             | Revised per the RFC to use Bool during the transition + proof terms in new code; implementation pending P4  |
| D5  | L2 carrier                        | The RFC-027c draft and its relationship to the RFC-027 sub-RFCs                                                                                                                | Option B (027c) has been adjudicated                                                                                                  | Adjudicated                                                                                                 |
| D6  | Top-level specification form      | The `TotalOptEquiv`/refinement examples in RFC-027c; no end-to-end implementation                                                                                              | The design for equivalence between both ends first, followed by postcondition refinement, has been written; implementation is missing | **Yes**: equivalence between both ends first, or both in parallel                                           |
| D7  | SMT fallback                      | `predicate.rs` has two `Unsat => Ok(())` occurrences in `try_implication` / `try_smt_solve`; the sema layer has 20 matches related to `SMTResult::Unsat`                       | Blind trust of SMT remains; the adapter has not been implemented                                                                      | **Yes**: fall back immediately, or wait for the adapter; measuring first before falling back is recommended |
| D8  | Cross-stage certificates/caching  | sema has no `Certificate` type; caching exists only at the SMT/constraint layers                                                                                               | There is currently no certificate caching; stage 1 stays within the tree, and stage 4 will cross stages                               | No (engineering): within the tree in stage 1                                                                |

## 2. Reproducible Evidence

### D1 / D4 / D8: Kernel and Result Representation

```text
rg -n "Kernel::check|LogicSignature|Certificate" src/frontend/core/sema
# 0 hits
rg -n "ProofContext" src/frontend/core/sema/proof/context.rs
# env / assumptions / dep_graph / budget / dep_env
rg -n "execute_proof_calls|RuntimeValue::Bool" src/frontend/proof_execution.rs
```

The comments in `proof_execution.rs` explicitly state that “proof function execution returns Bool”;
this is direct evidence for D4.

### D3: Γ Merging

```text
rg -n "fn (enter_scope|exit_scope|kill|inject|enter_barrier)" src/frontend/core/sema/proof/assumptions.rs
# Has scope/kill/barrier APIs; no join
```

Exiting a branch only removes facts from the current scope; there is no join structure for facts
common to both branches. D3’s disjunctive join has not yet been implemented.

### D2 / D7: Width and Blindly Trusted SMT

```text
rg -n "Int\\(usize\\)|Float\\(usize\\)" src/frontend/core/types/mono.rs
rg -n "SMTResult::Unsat" src/frontend/core/sema/layers/predicate.rs
rg -n "SMTResult::Unsat" src/frontend/core/sema
```

The two `Unsat => Ok(())` occurrences in `predicate.rs` are D7’s blind-trust points; see P0-04 T1
for the width criterion that “lets unknown values through.”

## 3. Conclusion

- The design direction for D1/D4/D5/D8 is already supported by evidence; implementation of D1/D4 is
  pending P4, while D8 remains within the tree in stage 1.
- D2, D3, D6, and D7 require user adjudication; the “measure first” data for D2/D7 is still
  incomplete, and static evidence cannot be treated as acceptance.
- This record does not change any decision; it only separates what has been decided, what lacks
  data, and what requires adjudication.

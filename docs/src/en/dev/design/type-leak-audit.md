---
title: 'P0-04 type-leak audit'
description:
  'Inventory and classification of type information leaks across IR, bytecode, runtime, and Σ
  evidence boundaries'
---

# P0-04 type-leak audit

> **Snapshot**: `3dbfccd85` (after the P0-03 documentation commit).
>
> **Method**: Static scan of type representations and boundaries in `src/`, combined with existing
> test anchors; this iteration changes no production code and creates no new test corpus. In the
> conclusions, “measured” means verifiable through existing tests or code paths; no new runtime
> probes were run.

## 1. Conclusions

A total of **7 leak surfaces** were confirmed: 3 require behavioral correction, 2 are accepted
erasures that lack documentation, and 2 are ahead of the implementation of the specification.

| ID  | Leak surface                                                                                     | Evidence                                                                                         | Category                                | Disposition                                                            |
| --- | ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ | --------------------------------------- | ---------------------------------------------------------------------- |
| T1  | IR validation treats `TypeVar` / `TypeRef` as “insufficient information” and lets them through   | The numeric-width compatibility criterion in `src/middle/ir/verify.rs`                           | Needs correction (B/C)                  | Validator distinguishes “unknown” from “compatible”                    |
| T2  | Explicit unknown `TypeRef("?")` can enter the IR                                                 | `UNKNOWN_VALUE_TYPE` in `src/middle/lower/scope.rs`; `src/middle/ir/tests/expr_result_types.rs`  | Needs correction (B/C)                  | Reject unconverged types at the IR entry point or attach diagnostics   |
| T3  | `MetaType` / `DepFn` still occur in the bytecode type table                                      | The type tag in `src/middle/bytecode/file.rs`; the variants in `src/frontend/core/types/mono.rs` | Needs correction (B/C)                  | Bytecode accepts only runtime-representable types                      |
| T4  | `Refined` is collapsed to `base` in the bytecode                                                 | `to_type_id` in `src/middle/bytecode/file.rs`                                                    | Accepted erasure, documentation missing | Erase the proof; type queries must not depend on refinement            |
| T5  | Σ witness / `Quantity::Zero` do not enter `RuntimeValue`                                         | `StructFieldInfo.quantity`; `RuntimeValue::Struct`; `EvidenceSlot`                               | Accepted erasure, test-anchored         | Keep as is; document the boundary                                      |
| T6  | `space` is implemented as the binary `Data/Proof`, while the specification requires three values | `SortSpace` in `src/frontend/core/types/eval/dependent_types.rs`; RFC-011c §5.1                  | Spec ahead of implementation (Class D)  | Migrate according to 011c; report an error if unresolved               |
| T7  | GAT / conditional types / type families lack end-to-end support                                  | Specification §6.2/§8.1/§8.2; design outline §1.2.5                                              | Spec ahead of implementation (Class D)  | Register in the P0-05 matrix; fold 011c into scope or explicitly defer |

## 2. Scan Evidence

### 2.1 Type Representation Surface

`MonoType` (`src/frontend/core/types/mono.rs`) carries both runtime and compile-time types:

- Runtime-representable: `Never`, `Void`, `Bool`, `Int`, `Float`, `Char`, `Struct`, `Enum`, `Fn`,
  `Generic`, `Union`, `Intersection`, `Ref`;
- Compile-time/inference-facing: `TypeVar`, `TypeRef`, `MetaType`, `DepFn`, `Refined`, `AssocType`,
  `Literal`/`ConstExpr`, and others.

IR comments explicitly require that `TypeVar`, `MetaType`, `Literal`, and `ConstExpr` must not
appear in IR type annotations; the bytecode nevertheless still assigns type tags to `MetaType` and
`DepFn`. This is the direct source of T3.

### 2.2 Explicit Unknown

`src/middle/lower/scope.rs` defines `UNKNOWN_VALUE_TYPE = "?"` and explicitly states, “Inference
variables must not enter the IR; unconverged types remain explicitly unknown.”
`src/middle/lower/release.rs` treats `TypeRef("?")` as a non-releasable type;
`src/middle/ir/verify.rs` lets `TypeVar` / `TypeRef` through as “insufficient information” under its
width-compatibility criterion.

The issue is that `verify` admits an “unknown,” not “the same type”; unknown types do not produce an
error during width comparisons. The red-state cases for T1/T2 should cover assignments and returns
involving “unknown vs. a concrete width.”

### 2.3 Erasure Surface

- In bytecode `to_type_id`, `Refined` takes only `base`; proof constraints do not exist at runtime,
  so this is intentional erasure by design (T4).
- The Σ evidence field `StructFieldInfo.quantity = Some(Quantity::Zero)` does not enter constructor
  arguments; `RuntimeValue::Struct` carries only `type_id`, field handles, and the vtable, with no
  witness (T5).
- `TypeDefPayload.record_model` is a frontend export payload; the IR has no evidence slot, and
  cross-module evidence is consumed only at compile time. This boundary needs documentation; see
  `src/frontend/module/tests/type_def_payload.rs` and
  `src/middle/passes/codegen/tests/witness_constructor.rs` for test anchors.

### 2.4 Spec Ahead of Implementation

- `SortSpace` currently has only `Data | Proof`; RFC-011c requires `Data/Proof/TypeLevel` plus a
  template.
- GAT (specification §6.2), conditional types (§8.1), and type families (§8.2) have complete
  sections in the specification; the implementation lacks end-to-end acceptance testing, and P0-05
  tracks each item individually.
- `ProofContext` currently carries `env/assumptions/dep_graph/budget/dep_env`, but not
  `LogicSignature`. The bare-SMT trust branch is a trust-surface issue; it is tracked separately and
  is not included in this audit’s type-leak count.

## 3. Classification Rules

This audit uses **leak categories** rather than the semantic-correction A–F classification;
behavioral corrections must still be assigned to D/E/F according to the triage criteria in 03.

| Category | Meaning                                              | Handling                                                                     |
| -------- | ---------------------------------------------------- | ---------------------------------------------------------------------------- |
| L1       | A compile-time type crosses the runtime boundary     | Reject or explicitly erase; red-state cases must go from red to green        |
| L2       | An unknown type is treated as compatible             | Validator distinguishes unknown types from types that unify; add diagnostics |
| L3       | Type information is still consumed after erasure     | Document the boundary; prohibit runtime queries for refinement/witness       |
| L4       | A specified feature has no implementation/acceptance | Register in the P0-05 matrix; fold it into scope or defer it                 |
| L5       | Representation drift (two type tables)               | Unify them into a canonical representation; P0-06 list                       |

## 4. Red-State Test Cases

1. **L2 unknown vs. width**: A function returns `TypeRef("?")`, and the caller uses it as `Int(64)`;
   `verify` currently lets it through as “insufficient information.” Expected: reject it at the IR
   entry point or make it explicitly `Unproven`.
2. **L1 unconverged `TypeVar` enters the IR**: A substitution is omitted before a generic function
   is specialized; `verify` lets it through. Expected: the IR type table accepts only substituted
   types.
3. **L1 `MetaType` / `DepFn` reaches the bytecode**: `to_type_id` has a tag, but there is no
   corresponding value representation at runtime. Expected: reject it when writing the bytecode, or
   store only the runtime subset in the type table.
4. **L3 refinement query**: Perform a runtime type query or print operation on a `Refined` value;
   currently only `base` is visible. Expected: the documentation states that refinement must not be
   depended upon, and the diagnostic reports the capability boundary.
5. **L3 witness read**: Value-level `b.w` must continue to raise E1114; the existing test anchors
   this behavior and should be used as a regression case.
6. **L4 GAT/conditional/type family**: The behavior of the specification examples under `check`; the
   P0-05 matrix provides an “implemented/partial/spec-only” status for each item.

## 5. Closure Criteria

- For each L1/L2 category, at least one red-state case must go from red to green;
- The bytecode and IR type tables must share the same “runtime-representable types” subset;
- The L3 boundary must be documented in the type-system documentation, and refinement/witness must
  not be queried at runtime;
- Each L4 item must have a status and target phase in the P0-05 matrix, with no dangling spec-only
  entries;
- Each canonical item under L5 must have a canonical/legacy/delete decision in the P0-06 list.

## 6. Interfaces with P0-05/P0-06

- P0-05 directly consumes T3/T6/T7 and L4 from this table;
- P0-06 consumes the representation drift in T1–T3 and L5;
- This audit does not fix code; fixes are delivered in P0/P1 implementation batches, and behavioral
  changes are tracked under 03’s A–F triage.

---
title: 'P0-06 canonical / legacy / deletion list'
description:
  'Consolidation of synonymous spellings in the type system and validation layer, legacy retention
  conditions, and deletion list'
---

# P0-06 canonical / legacy / deletion list

> **Input**: Design Outline §5.1a Convention 2, P0-05 [Matrix](./spec-implementation-matrix.md),
> RFC-027/010a/011b/029g/036.
>
> **Rule**: One concept, one spelling. canonical is the only spelling used in the body; legacy is
> retained only for published contracts, corpus migration, and external toolchains; everything else
> is deleted outright. Deletions are registered under category D, and the baseline is regenerated in
> the same commit.

## 1. List

| #   | Concept                   | canonical                                       | legacy / alias                                  | Action                                                                          | Basis                                               |
| --- | ------------------------- | ----------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------- |
| C1  | Visibility                | Export surface (`[exports]` / package boundary) | `pub` keyword                                   | Deleted (RFC-029g)                                                              | 029g; no longer mentions pub exemptions in the body |
| C2  | Specification entry point | Type slot (parameter/return type)               | `//! requires` / `//! ensures`                  | Deleted (RFC-022 deprecated)                                                    | RFC-010a; 022 was not implemented                   |
| C3  | Test expectation          | `// expect:` / `// skip:` / `// mode:`          | `@test` / `[test:error]` / Chinese `预期:`      | Deleted (RFC-036)                                                               | 036 §header directive grammar                       |
| C4  | Loop/recursion measure    | Type slot `Terminates(...)`                     | `decreases(...)` / `invariant(...)` annotations | Deleted (RFC-027 §6.9)                                                          | 027a; no new keywords                               |
| C5  | Kernel verdict result     | `CheckVerdict<Checked>`                         | `ProofResult`                                   | Keep a legacy adapter for one release, then delete                              | 027 R-04; implementation refactoring                |
| C6  | Internal proof            | core proof term (011c)                          | `Certificate` as an internal proof              | Not used internally; retain Certificate only for external lemma/axiom libraries | 027 R-06                                            |
| C7  | space                     | `Data/Proof/TypeLevel` + templates              | Binary `Data/Proof`                             | Migration in progress; the old binary representation is being retired           | 011c §5.1; 027 R-05                                 |
| C8  | Compile-time value read   | q erasure/ownership read                        | “q=0 slot evidence obligation”                  | Retire the obligation for ordinary bindings; retain the `n: N` pinning          | 011c §5.6; 027 R-15                                 |
| C9  | Kernel context            | Entry-point `Γ` variable                        | `ProofStep.context` / `GammaId`                 | Deleted                                                                         | 027 R-01/R-02                                       |
| C10 | Dispatch structure        | Obligations at `checker.rs` call sites          | `layers/dispatch.rs`                            | Deleted                                                                         | 027 §11; #377-2                                     |
| C11 | Unknown type              | Report an error / `Unproven` if unresolved      | `TypeRef("?")` as a value type                  | Retain the internal sentinel; disallow it at validation-code boundaries         | P0-04 T2; 027 §3.4                                  |
| C12 | Modulo                    | Mathematical modulo `%`                         | Direct mappings for `srem` / `urem`             | Remove the direct mappings; use sign correction instead                         | RFC-011b §operators                                 |
| C13 | Side effects              | Resource types (RFC-024)                        | `@IO` / `@Pure` inference                       | Deleted                                                                         | RFC-024; 018                                        |
| C14 | Concurrency construct     | `spawn` block                                   | Old “bottom-up DAG” model                       | Deleted                                                                         | 018; RFC-024                                        |
| C15 | void                      | `Void` (⊤)                                      | `()` treated as Void                            | Do not merge; `()` is the empty tuple                                           | 010a; type system §2.2                              |
| C16 | References/borrowing      | `&T` / `&mut T` (borrowing tokens)              | Runtime reference `ref T`                       | Pending verification: whether the two concepts should share one spelling        | 009/009a; evidence is required before merging       |
| C17 | Function type             | Surface syntax `->`                             | Internal representations `Fn` / `DepFn`         | Retain the internal representations; user-facing surface syntax uses only `->`  | 011c; no new keywords                               |
| C18 | Assertion                 | `Assert(...)` type + `assert` function          | Boolean assertions / `assert_eq` family         | Retain both roles; test-library functions are not aliases                       | RFC-027 §8.4; 036                                   |
| C19 | Evidence field            | `quantity = Some(Quantity::Zero)`               | “witness as a data field”                       | Remove the misclassification; E1114/E1115                                       | 027 §14                                             |
| C20 | Relational specification  | `Type` family + proof function                  | `equiv` / `Hoare` keywords                      | Do not introduce them; retain the prelude type names                            | 027c; D12                                           |

## 2. Deletion classification

- **Deleted**: C1–C4, C9, C10, C13, and C14. The body retains only canonical, and the old spellings
  no longer appear.
- **Migrating**: C5–C8, C11, C12, and C19. Code and baseline changes must be made in the same commit
  and registered under category D.
- **Pending verification**: C16. There is insufficient evidence to establish the semantic boundary
  between `ref` and `&`; list the issue first and do not merge them without further evidence.
- **Retained**: C15, C17, C18, and C20. They represent different concepts or internal
  representations and are not deleted as aliases.

## 3. Acceptance

1. Every “Deleted” item in the matrix has no residual old spelling in the body or code.
2. Every “Migrating” item has red-state test cases, category D registration, and regenerated
   baselines.
3. C16 does not become canonical in the body until RFC-009/009a reaches a decision.
4. P0-05’s “specification-only” features must not enter the implementation under the guise of
   canonical naming.

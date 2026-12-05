# Compiler Architecture · Companion Design Documents

> This directory is a collection of supplementary design documents for
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md), at the same
> level as `../check/` and `../formatter/`.
>
> **The main entry point for review is RFC-039 itself.** This directory expands the four-layer
> contract defined by the RFC—each document corresponds to one layer or one cross-cutting concern.

## Reading Order

| Order | Document                                                                  | What it helps you solve                                                                                                        |
| ----- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------ |
| 1     | [RFC-039 main text](../../rfc/accepted/039-compiler-architecture.md)      | The four-layer model, stage contracts, criterion tiers, glossary                                                               |
| 2     | [HOWTO.md](../HOWTO.md)                                                   | **Implementer’s guide**: pre-work checklist + “patch-style fix” decision. The first document to open before changing code      |
| 3     | [coding-rules.md](../coding-rules.md) + [08](08-maintenance-mechanism.md) | The rules themselves (coding-rules, long-term); 08 is the October 2026 diagnostic record                                       |
| 4     | [01-routing.md](01-routing.md)                                            | **Where to change things when adding a feature**, dependency-direction rules, directory responsibilities (long-term reference) |
| 5     | [07-equivalence-oracle.md](07-equivalence-oracle.md)                      | What proves that each step has not broken anything                                                                             |
| 6     | [02 ~ 05](02-stage-contract.md)                                           | The detailed design of each layer                                                                                              |

## Document Inventory

| Document                                                   | Layer            | Topic                                                                                                                                                                                                                                      |
| ---------------------------------------------------------- | ---------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| [01-routing.md](01-routing.md)                             | Cross-layer      | Feature routing tables A/B/C, dependency-direction rules, directory structure, current-state → target-state mapping, naming conventions, guidance for future extensions                                                                    |
| [02-stage-contract.md](02-stage-contract.md)               | L1 orchestration | Compilation-stage contract and obligations ledger: 11 stage inconsistencies, 8-step vulnerability evidence chain, 16 obligation fields, `Stage` enum, `Obligations` ledger, unified `Driver`, `ProgramKind` (including `WasmPlayground`)   |
| [03-type-unification.md](03-type-unification.md)           | L2/L3 root cause | Unification of type representations: individual disposition of 26 `ast::Type` variants, 13 forward-only, never-constructed variants, `NameKind` replacing a hand-maintained synonym table, generation-time gates T1-T4 for type tables     |
| [04-ssa.md](04-ssa.md)                                     | L3 IR            | SSA-ification of the intermediate representation: four categories of defects, SSA shape definitions, allocator evaluation, 38-item change inventory                                                                                        |
| [05-frontend-paradigm.md](05-frontend-paradigm.md)         | L2 frontend      | Converging lexing to a single implementation / an unambiguous language surface + a single declarative precedence table, narrowing the change surface for operators, dead-ladder handling, test rebuilding                                  |
| [06-cleanup-inventory.md](06-cleanup-inventory.md)         | System-wide      | Cleanup of dead code and paper-only designs: reachability analysis methods, 1081 lines of orphaned code across 23 files, 1500+ lines of dead code with no call sites, item-by-item disposition of paper-only designs                       |
| [07-equivalence-oracle.md](07-equivalence-oracle.md)       | Cross-layer      | Equivalence criteria: C1-C6 classification, three-tier criteria (IR validator / normalized snapshots / corpus differencing), performance baseline, regression gates                                                                        |
| [08-maintenance-mechanism.md](08-maintenance-mechanism.md) | Cross-layer      | **Repository maintenance mechanism**: three prohibitions, D0–D4 decision procedure, machine-checkable rules checklist, code review checklist, external-practice references (including a list of practices that must not be copied blindly) |

## Cross-Reference Conventions

- Referencing documents within this collection: `[05-frontend-paradigm.md](05-frontend-paradigm.md)`
- Referencing the main RFC text: `[RFC-039](../../rfc/accepted/039-compiler-architecture.md)`
- Referencing other RFCs: `[RFC-013](../../rfc/accepted/013-error-code-specification.md)`

## About Numbering

These documents **are not RFCs**, have no RFC numbers, and do not participate in status tracking
through `scripts/rfc/check_tracking.py`—they are part of RFC-039 and live and die with the RFC. When
RFC-039’s status changes to `rejected` or `deprecated`, this directory should be archived along with
it.

`01-routing.md` is the only exception: it records **facts about the current code** (which reverse
dependencies exist and which gates are missing), rather than RFC-039’s proposed content. Even if
RFC-039 is rejected, this routing table remains valid—it answers the question, “Where do you need to
change things to add a feature right now?”

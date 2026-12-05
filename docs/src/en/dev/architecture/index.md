# Compiler Architecture · Companion Documents

> These documents expand the four-layer contracts defined by
> [RFC-039](../rfc/accepted/039-compiler-architecture.md). Each one states only the **rules and code facts
> currently in force**; design history, construction batches, and abandoned plans are not kept here.

## Reading Order

| #   | Document                                                          | What it answers                                                    |
| --- | ----------------------------------------------------------------- | ------------------------------------------------------------------ |
| 1   | [RFC-039](../rfc/accepted/039-compiler-architecture.md)           | Four-layer model, stage contracts, criteria tiers, glossary        |
| 2   | [HOWTO.md](../HOWTO.md)                                           | Pre-change checklist and patch determination                       |
| 3   | [coding-rules.md](../coding-rules.md)                             | Prohibitions, D0–D4 procedure, red lines, review checklist         |
| 4   | [01-routing.md](01-routing.md)                                    | Where to change: dependency direction, directory duties, routing   |
| 5   | [07-equivalence-oracle.md](07-equivalence-oracle.md)              | How a change proves it did not break behavior                      |
| 6   | [02](02-stage-contract.md)–[05](05-frontend-paradigm.md)          | Per-layer structure, data flow, and invariants                     |

## Documents

| Document                                            | Layer      | Topic                                                              |
| --------------------------------------------------- | ---------- | ------------------------------------------------------------------ |
| [01-routing.md](01-routing.md)                      | Cross      | Dependencies, directory duties, feature routing, checklists        |
| [02-stage-contract.md](02-stage-contract.md)        | L1         | Stage set and order, Program/Driver, obligation ledger             |
| [03-type-unification.md](03-type-unification.md)    | L2/L3      | AST types vs `MonoType`, conversion boundary, identity, type gates |
| [04-ssa.md](04-ssa.md)                              | L3         | IR structure, SSA invariants, verifier, snapshots, register alloc  |
| [05-frontend-paradigm.md](05-frontend-paradigm.md)  | L2         | Lexer structure, Pratt parser, precedence table, error recovery    |
| [07-equivalence-oracle.md](07-equivalence-oracle.md)| Cross      | Equivalence criteria C1–C6, three verification layers, triage      |

These are not RFCs and do not participate in `scripts/rfc/check_tracking.py`; they are part of RFC-039.

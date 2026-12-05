# Compiler Architecture · Companion Documents

> These documents expand the four-layer contracts defined by
> [RFC-039](../rfc/accepted/039-compiler-architecture.md). Each one states only the **rules and code facts
> currently in force**; design history, construction batches, and abandoned plans are not kept here.

## Reading Order

| #   | Document                                                      | What it answers                                              |
| --- | ------------------------------------------------------------- | ------------------------------------------------------------ |
| 1   | [RFC-039](../rfc/accepted/039-compiler-architecture.md)       | Four-layer model, stage contracts, criteria tiers, glossary  |
| 2   | [HOWTO.md](../HOWTO.md)                                       | Pre-change checklist and patch determination                 |
| 3   | [coding-rules.md](../coding-rules.md)                         | Prohibitions, D0–D4 procedure, red lines, review checklist   |
| 4   | [01-architecture.md](01-architecture.md)                      | Layers, dependencies, directory duties, routing, obligations |
| 5   | [02-frontend.md](02-frontend.md)                              | Lexing, parsing, type representation and type tables         |
| 6   | [03-ir-and-criteria.md](03-ir-and-criteria.md)                | IR/SSA, lowering, bytecode, equivalence criteria             |

## Documents

| Document                                        | Layer     | Topic                                                                         |
| ----------------------------------------------- | --------- | ----------------------------------------------------------------------------- |
| [01-architecture.md](01-architecture.md)        | Cross/L1  | Dependencies, directory duties, routing, stages, Program/Driver, obligations   |
| [02-frontend.md](02-frontend.md)                | L2        | Lexer, Pratt parser, precedence table, types, identity, type-table gates      |
| [03-ir-and-criteria.md](03-ir-and-criteria.md)  | L3/Cross  | IR structure, SSA invariants, verifier/snapshots, lowering, bytecode, C1–C6   |

These are not RFCs and do not participate in `scripts/rfc/check_tracking.py`; they are part of RFC-039.

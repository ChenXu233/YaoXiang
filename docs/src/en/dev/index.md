---
title: 'Development Documentation'
description:
  'Entry point for contributors and maintainers: code changes, documentation changes, architecture
  documentation, tool design specifications, and process standards'
---

# Development Documentation

For contributors and maintainers. All changes enter through the same handbook, with each type of
change governed by its own set of rules.

## Before You Start (Required Reading)

| What you want to do  | Entry point (unified self-check) | Governing rules                      |
| -------------------- | -------------------------------- | ------------------------------------ |
| Change code          | [HOWTO.md](./HOWTO.md) §1        | [coding-rules.md](./coding-rules.md) |
| Change documentation | [HOWTO.md](./HOWTO.md) §2        | [docs-rules.md](./docs-rules.md)     |

Not sure which category applies? Start with Step 0 of HOWTO; it will determine the category for you.

## Compiler Architecture

[architecture/](./architecture/) Contains supplementary design documents for the RFC-039
refactoring: 01 Feature Routing, 02 Stage Contracts, 03 Type Representation, 04 SSA, 05 Front-End
Paradigms, 06 Cleanup Checklist, 07 Equivalence Criteria, and 08 Maintenance Mechanisms.

- [design/verification.md](./design/verification.md): Design and implementation outline for the
  verification core (Π/Σ, path-sensitive Hoare, certificate kernel, and program equivalence).

## Performance and Benchmarks

- [Performance Trends](./perf/index.md): Trends across nightly benchmark runs, with data from
  `benches/history/*.jsonl`

## Tool Design Specifications

- [design/check/](./design/check/): Design specifications for yx check static analysis (the
  zero-false-positive principle, cross-file analysis, and incremental checking)
- [design/formatter/](./design/formatter/): Behavioral specifications for the yx format formatter

> User-facing command usage is documented in the reference directory:
> [check](../reference/check-command.md), [format](../reference/format-command.md), and
> [test](../reference/test-command.md).

## Processes and Standards

- [Contributing Guide](./contributing.md): How to participate in development
- [Commit Standards](./commit-convention.md): Git commit message format
- [Branch Maintenance Guide](./branch-maintenance-guide.md): Branch management strategy
- [Release Process](./release.md): Version releases and artifact distribution
- [Test Specifications](./test-specification.md): Test layering, corpus organization, and quality
  gates

## What Does Not Belong Here

- Proposals and final decisions on language features → [rfc/](../rfc/)
- Language philosophy and manifesto → [explanation/](../explanation/)
- User documentation for commands → [reference/](../reference/)

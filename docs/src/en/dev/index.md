---
title: 'Developer Documentation'
description:
  'Entry point for contributors and maintainers: code changes, documentation changes, architecture
  documentation, tool design specifications, and process standards'
---

# Developer Documentation

For contributors and maintainers. All changes enter through the same handbook, with each type of
change governed by its own set of rules.

## Before You Start (Required Reading)

| What You Want to Do  | Entry Point (Unified Self-Check) | Rules                                |
| -------------------- | -------------------------------- | ------------------------------------ |
| Change code          | [HOWTO.md](./HOWTO.md) Part I    | [coding-rules.md](./coding-rules.md) |
| Change documentation | [HOWTO.md](./HOWTO.md) Part II   | [docs-rules.md](./docs-rules.md)     |

Not sure which category applies? Read Step 0 of HOWTO first; it will determine the category for you.

## Compiler Architecture

[architecture/](./architecture/) Collects ancillary design documents for the RFC-039 refactoring: 01
Feature Routing, 02 Phase Contracts, 03 Type Representation, 04 SSA, 05 Front-End Paradigms, 06
Cleanup Checklist, 07 Equivalence Criteria, and 08 Maintenance Mechanisms.

## Performance and Benchmarks

- [Performance Trends](./perf/index.md): Cross-night trends for nightly benchmarks, with data from
  `benches/history/*.jsonl`

## Tool Design Specifications

- [design/check/](./design/check/): Design specifications for `yx check` static analysis (zero false
  positives, cross-file analysis, incremental checking)
- [design/formatter/](./design/formatter/): Behavioral specifications for the `yx format` formatting
  tool

> User-facing command usage is documented in the reference directory:
> [check](../reference/check-command.md), [format](../reference/format-command.md), and
> [test](../reference/test-command.md).

## Processes and Standards

- [Contributing Guide](./contributing.md): How to participate in development
- [Commit Convention](./commit-convention.md): Git commit message format
- [Branch Maintenance Guide](./branch-maintenance-guide.md): Branch management strategy
- [Release Process](./release.md): Version releases and artifact distribution
- [Test Specification](./test-specification.md): Test stratification, corpus organization, and
  quality gates

## What Is Not Included Here

- Proposals and final decisions on language features → [rfc/](../rfc/)
- Language philosophy and manifesto → [explanation/](../explanation/)
- User-facing command documentation → [reference/](../reference/)

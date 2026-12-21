---
title: 'check Command Design Document'
description: 'The actual execution scope and implementation location of `yx check`'
---

# check Command Design Document

`yx check` is the static-checking entry point of the YaoXiang compiler. It is **not** a lightweight
path that only performs parsing and type checking: a single `check` invocation runs the entire
front-end and middle-end stage pipeline, but does not produce executable output.

## Entry Point

| Layer         | Location                              | Key symbol                            |
| ------------- | ------------------------------------- | ------------------------------------- |
| Orchestration | `src/frontend/module/orchestrator.rs` | `check_project(entry, config)`        |
| Driver        | `src/driver/program.rs`               | `ProgramKind::Check` → `CHECK_STAGES` |
| Driver arm    | `src/driver/arms.rs`                  | Check form of each stage              |

`check_project` constructs `Program { kind: Check }` and runs the driver once; it returns
`Vec<(file, diagnostic)>`, and discovered files have entries even when they have no diagnostics.
Vendor / discovery / parsing failures still abort immediately with `OrchestratorError` (existing
behavior in 4.10.1).

## Actual Stage Table

`CHECK_STAGES` (`src/driver/program.rs`) consists of 12 stages:

1. `VendorConsistency` — vendor lock and workspace consistency
2. `Discovery` — reconstruct the unit set along the `use` graph
3. `Parsing` — lex + parse
4. `Registry` — module registration
5. `RoleClassification` — determine project roles
6. `Typecheck` — type-check each unit
7. `DeadCodeAnalysis` — dead code analysis (project scope)
8. `ProofExecution` — compile-time proof execution (RFC-027)
9. `GlobalSlotAlloc` — global slot allocation
10. `IrGeneration` — AST → ModuleIR (**in-memory only**)
11. `Linking` — merging only
12. `Monomorphization` — monomorphization (the Check variant consumes IR)

**Artifact boundary**: After `IrGeneration`, IR is **not emitted, not written to disk, does not
produce `.42` files, and does not generate snapshots** (`DriverOutcome.module` is always `None`); a
successful `check` is silent.

## Boundaries with Other Commands

| Command               | What it does                                                                    | Difference from check                                                                         |
| --------------------- | ------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| `yx check`            | The 12 stages above                                                             | Does not produce executable output; IR serves only diagnostics and subsequent checking stages |
| `yx build` / `yx run` | The same stage table + code generation + backend                                | Produces `.42` and executes the result                                                        |
| `yx lsp`              | `ProgramKind::Lsp`: a single compilation produces diagnostics and semantic data | Targets editors, with diagnostics filtered to the target file                                 |
| `yx format`           | Lexing and formatting only                                                      | Shares no stages with check                                                                   |

## Nonexistent Capabilities

The following are **not implemented**; do not assume they exist based on older documentation:

- `--watch` flag: The `Check` subcommand only has arguments such as `paths` / `--exclude`; it has no
  watch mode.
- Incremental checking: `CheckSession` / `ModuleDependencyGraph` / `ModuleCache` / `HotReloader`
  have zero matches anywhere in the repository; every `check` is a full run.
- Cross-file analysis with a separate `Compiler` for each file: `check_single_module` does not
  exist; cross-file capabilities come from the registry and shared environment in
  `src/frontend/module/`.

## Diagnostics and Error Codes

The error code system, `Diagnostic` data structure, and Emitter output are described in the
[Diagnostic System](diagnostic-system.md).

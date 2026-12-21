# Compiler Architecture and Routing

> This document describes the compiler's current layering, directory responsibilities, feature
> routing, and L1 stage contracts. For frontend details, see [02-frontend.md](02-frontend.md); for
> the IR and acceptance criteria, see [03-ir-and-criteria.md](03-ir-and-criteria.md). The four-layer
> model itself is described in [RFC-039](../../rfc/accepted/039-compiler-architecture.md).

## Dependency Direction

| Rule                                                                                                      | Check                          |
| --------------------------------------------------------------------------------------------------------- | ------------------------------ |
| Dependencies flow downward only: L1 → L2/L3/L4, L2 → data domain, L3 → data domain, and L4 is independent | `scripts/ci/check-boundary.py` |
| L2 (lexer/parser) must not `use` L3/L4                                                                    | `check-boundary.py` B2         |
| L3/L4 must not `use` L2's lexer/parser                                                                    | `check-boundary.py` B3         |
| `include!` is prohibited                                                                                  | `check-boundary.py` B1         |
| Opcode constants may only be defined in `src/middle/bytecode/opcode.rs`                                   | `check-boundary.py` B5         |
| Peripheral tools (formatter / lsp / repl / package / util) may consume only the `pub` APIs of L1–L4       | `check-boundary.py`            |
| Cross-layer `pub(crate)` leakage may only decrease, never increase                                        | `check-boundary.py` baseline   |

The only legal interface from L2 to L3 is **injection**: the parser depends only on the
`TypeEnvProbe` trait in `parser/probe.rs`, with the implementation provided by L3 at the entry
point.

## Directory Responsibilities

| Directory                                                 | Responsibility                                                                                                                                                                                                                        | What Does Not Belong                                       |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `src/ast/`                                                | The sole carrier of the AST and syntactic types; constructed by L2 and consumed by L3                                                                                                                                                 | Type checking, evaluation, IR                              |
| `src/driver/`                                             | L1: `Stage` / `Program` / `Driver` / obligation settlement / diagnostic aggregation                                                                                                                                                   | Concrete language semantics                                |
| `src/frontend/core/lexer/`                                | Lexing: tokens, literals, spans                                                                                                                                                                                                       | Syntactic structure, types                                 |
| `src/frontend/core/parser/`                               | Syntax: Pratt expressions, statements/declarations, error recovery, `Type` syntax                                                                                                                                                     | Type checking, name resolution                             |
| `src/frontend/core/types/`                                | `MonoType` working representation, substitution/solving, constant evaluation, type tables                                                                                                                                             | Parser/AST construction                                    |
| `src/frontend/core/sema/`                                 | Type checking, inference, checkers, refinement/termination/ownership layers, proofs                                                                                                                                                   | IR construction                                            |
| `src/frontend/module/`                                    | Module discovery, registries, role classification, import/export resolution                                                                                                                                                           | Type semantics                                             |
| `src/middle/ir/`                                          | SSA IR definitions, validators, snapshots                                                                                                                                                                                             | AST semantics                                              |
| `src/middle/lower/`                                       | The sole construction path from AST → ModuleIR                                                                                                                                                                                        | Type checking                                              |
| `src/middle/passes/`                                      | Monomorphization, DCE, codegen                                                                                                                                                                                                        | IR definitions                                             |
| `src/middle/bytecode/`                                    | Bytecode format, opcode tables, `.42` serialization                                                                                                                                                                                   | Execution strategies                                       |
| `src/middle/dep_core/`                                    | Π/Σ core prototype: core terms/types/contexts, defeq, elaboration, inductive families, proof-term checking (RFC-011c; Verification Core Design Outline A-01 through A-10). Exported with `pub mod`; no production call sites yet      | Production type-checking path, `MonoType`/HM determination |
| `src/middle/dep_bridge/`                                  | Migration interface from frontend types to the dependency core (Verification Core Design Outline A-05); no production call sites yet                                                                                                  | Type-checking rules                                        |
| `src/middle/verification/`                                | Verification-layer prototype: obligations, `LogicSignature`, certificates, producer candidates, kernel skeleton (RFC-027b; Verification Core Design Outline C-01 through C-04). Exported with `pub mod`; no production call sites yet | Production decision paths, diagnostic emission             |
| `src/backends/`                                           | Interpreter, runtime, FFI                                                                                                                                                                                                             | Compile-time semantics                                     |
| `src/std/`                                                | Standard library source and interface tables                                                                                                                                                                                          | Compiler-internal representations                          |
| `src/util/`                                               | Shared infrastructure such as diagnostic code tables, diagnostic emission, and logging                                                                                                                                                | Compile-stage logic                                        |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | Peripheral tools                                                                                                                                                                                                                      | Compile-stage implementations                              |
| `tools/`                                                  | Standalone gate/generation tools (type-tables, code-tables, etc.)                                                                                                                                                                     | Compiler runtime                                           |

## Feature Routing Table

| What to Add/Change                 | Primary Change Point                                                              | Related Change Points                                                                 | Criteria                               |
| ---------------------------------- | --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | -------------------------------------- |
| An operator or precedence level    | A single table in `parser/pratt/precedence.rs`                                    | Lexer token, `ast::BinOp`, SPEC, `parser/tests/associativity.rs`                      | C5 (snapshot + diagnostics + behavior) |
| A literal form                     | `lexer/literals.rs` and the token                                                 | Parser consumption points, diagnostic codes, corpus                                   | C5                                     |
| A syntactic construct              | `parser/statements/` or `pratt/`                                                  | `ast` nodes, `sema` consumers, formatter, LSP syntax tree                             | C5                                     |
| A type form                        | `ast::Type` + parser type syntax                                                  | `types/mono.rs` (→ `MonoType`), `sema`, [02-frontend](02-frontend.md)                 | C3 or C5                               |
| A type-checking rule               | `sema/inference/` or `sema/checker/`                                              | `MonoType`, diagnostic codes, direct-drive tests                                      | C3/C4                                  |
| A diagnostic code                  | `src/util/diagnostic/codes/`                                                      | `locales/*.json`, RFC-013, generated pages, test assertions                           | Per RFC-013                            |
| A compilation stage or stage order | `driver/stage.rs` + `driver/arms.rs`                                              | Exhaustive `Driver` match, obligation ledger, §Obligation Ledger in this document     | C2                                     |
| A cross-stage obligation           | `TypeCheckResult` + `driver/obligations.rs` + §Obligation Fields in this document | Delivery points in `driver/arms.rs`, consumption points, `check-obligations.py`       | C2                                     |
| An IR instruction/structure        | `middle/ir/ir.rs`                                                                 | `lower`, `codegen`, `verify`, snapshots                                               | C4                                     |
| A bytecode format field            | `middle/bytecode/file.rs`                                                         | `codegen`, interpreter, `.42` version                                                 | C4                                     |
| A standard-library function        | `src/std/` source + `std/yx_sources.rs`                                           | Interface tables, documentation, corpus                                               | Behavior tests                         |
| An LSP capability                  | `src/lsp/`                                                                        | `DriverOutcome.semantic_db`, §Stage Model in this document                            | Direct-drive tests                     |
| A gate/generator                   | `scripts/ci/` or `tools/`                                                         | CI, criteria wording in this document and [03-ir-and-criteria](03-ir-and-criteria.md) | Gate self-test                         |

## Stage Model

Compilation stages form an **exhaustively enumerable set**: adding a stage requires adding a `Stage`
variant, and the exhaustive `match` in `Driver::dispatch` enforces this at compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order of data
dependencies:

```text
VendorConsistency → Discovery → Parsing → Registry → RoleClassification
→ Typecheck → DeadCodeAnalysis → ProofExecution → GlobalSlotAlloc
→ IrGeneration → Linking → Monomorphization
```

`StageScope` declares the execution granularity of each stage:

- `PerModule`: Executed once per compilation unit.
- `Project`: Executed once per project; `dispatch` structurally guarantees that it runs only once.

Each stage's own implementation is dispatched by stage name in `src/driver/arms.rs`; `Driver` is
responsible only for ordering, skipping, and failure propagation.

## Program and Entry Point

`src/driver/program.rs` describes a compilation as a `Program`:

| `ProgramKind`    | Purpose                                           |
| ---------------- | ------------------------------------------------- |
| `SingleFile`     | Single-file `run`                                 |
| `MultiFile`      | Multi-file project `run`                          |
| `Check`          | `yaoxiang check` (diagnostics only; no execution) |
| `Lsp`            | Compilation for LSP requests                      |
| `Embedded`       | Internal compilation, such as for an embedded std |
| `WasmPlayground` | Wasm playground                                   |

`ProgramKind::stages()` is the sole source of the stage table; callers cannot supply an arbitrary
array. `Aggregation` determines how diagnostics are aggregated: `FailFast` for compilation paths and
`CollectAll` for `check` and LSP.

`Driver` is the only place where a `Program` is interpreted; cross-stage diagnostic aggregation and
exit-code determination are handled in `src/driver/diagnostics.rs`.

## Skipping and Failure

A stage may be skipped because an upstream stage failed or the relevant configuration is disabled;
the reason is recorded in `SkipReason`:

- `UpstreamFailed`: An upstream stage failed, so this stage did not run.
- `ConfigDisabled`: The configuration is disabled (such as mono depth/switches).
- `NoObligations`: There is no data to process (skipping does not mean discarding).

Skipping must be **explicitly recorded**; disguising a stage that "ran" with an empty result is
prohibited.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories:

1. **Cross-stage obligation fields**: Producers must deliver them, and consumers must read them.
2. **Non-obligation fields**: These do not constitute cross-stage contracts, and each requires a
   recorded reason (diagnostic channel, in-tree facts, existing reads without a declared contract,
   etc.).

The union of the two categories must equal the struct's complete field set. The following three
locations must match verbatim:

- The `INVENTORY` in `src/driver/obligations.rs`;
- The field definitions of `TypeCheckResult` in `src/frontend/core/sema/types.rs`;
- The §Obligation Fields table in this document (the header declares the count).

`scripts/ci/check-obligations.py` performs a bidirectional reconciliation: adding a field without
registering it, deleting a field without synchronizing it, or drift between the table and the code
all cause an immediate failure. The criteria are anchored to the field set and actual reads, not to
line numbers.

### Delivery and Settlement

Obligations are delivered at the producer (`deliver`) and read at the consumer. `Driver::run`
invokes `assert_drained` once at the end of the stage table to settle them. The following cases
pass:

- The obligation is empty.
- The consumer stage is not in this `ProgramKind`'s stage table.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation was delivered, and the consumption ledger has no unconsumed keys.

All other cases produce `W1090`, reported with severity `Severity::Error`. The code number remains
in the W family: the same fact is not assigned two codes, and the settlement point explicitly
specifies the severity.

`ReleasePlan` and `overload_resolutions` additionally carry a consumption ledger
(`ConsumptionLedger`), keyed by `PlanId` (the structural identity of a statement/call site);
retrieving an entry records its consumption. If unconsumed keys remain after a compilation run, the
result is `W1090`. The audit surface `DriverOutcome.obligations` provides settlement details on
every run.

### Obligation Fields: 17 “Production Implies Contract” Fields

| Field                        | Producer → Consumer                               |
| ---------------------------- | ------------------------------------------------- |
| `proof_calls`                | typecheck → ProofExecution                        |
| `release_plan`               | ownership → IrGeneration (`PlanId`-keyed)         |
| `escaped_refs`               | ownership → IrGeneration                          |
| `instantiation_requests`     | typecheck → Monomorphization                      |
| `existential_coercions`      | typecheck → IrGeneration                          |
| `implementation_proofs`      | typecheck → IrGeneration                          |
| `sum_types`                  | typecheck → IrGeneration                          |
| `sum_type_param_names`       | typecheck → IrGeneration                          |
| `operator_dispatches`        | typecheck → IrGeneration (span-keyed)             |
| `overload_resolutions`       | typecheck → IrGeneration (`PlanId`-keyed)         |
| `try_expr_impls`             | typecheck → IrGeneration (span-keyed)             |
| `match_scrutinee_types`      | typecheck → IrGeneration (span-keyed)             |
| `module_namespaces`          | typecheck → IrGeneration                          |
| `record_models`              | typecheck → IrGeneration (quantifier propagation) |
| `type_identity_by_local_key` | typecheck → lower (written name → type identity)  |
| `expr_result_types`          | typecheck → IrGeneration (`PlanId`-keyed)         |
| `builtin_len_calls`          | typecheck → IrGeneration (`PlanId`-keyed)         |

### Non-Obligation Fields

| Field                     | Why It Is Not a Cross-Stage Obligation                              |
| ------------------------- | ------------------------------------------------------------------- |
| `module_name`             | Compilation-unit identity metadata; zero hits in `src/middle`       |
| `diagnostics`             | Error diagnostic channel; not a “production implies contract” field |
| `bindings`                | Read across stages, but no contract is declared                     |
| `local_var_types`         | Local type table for diagnostic rendering                           |
| `semantic_db`             | Consumed by LSP and exported via `DriverOutcome.semantic_db`        |
| `trait_table`             | Cross-stage reads exist, but no contract is documented              |
| `warnings`                | Warning diagnostic channel                                          |
| `method_def_ir_names`     | Per-declaration mapping; a miss yields `E3005`, with no silent path |
| `interface_impl_registry` | In-tree fact; consumed within the phase                             |
| `type_identity_index`     | Identity-index snapshot; no production cross-stage consumers        |

## Diagnostics and Exit Codes

- Error diagnostics come from each stage's `Diagnostic` collection and are aggregated by
  `driver/diagnostics.rs`.
- `Aggregation::FailFast`: Abort subsequent stages at the first error; `CollectAll`: Collect all
  errors before deciding.
- The exit code is determined by diagnostic severity: any `Severity::Error` produces a nonzero exit
  code; `W1090` is error-level and counts as an error whenever triggered.
- Warnings do not affect the exit code, but are included in the diagnostic surface for LSP /
  `check`.

## Extension Checklist

- Before introducing a concept, first prove that it cannot be expressed with existing concepts +
  parameters (coding-rules prohibition 1).
- The same behavior must not have a second implementation or a second set of synonymous tables; if
  parallel representations already exist, consolidate them before adding functionality.
- When adding a cross-layer data flow, ask "Who produces it, who consumes it, and at which layer is
  it consumed?"; producing something with no consumer makes it an obligation or a dead field.
- Before changing a table (error codes/opcodes/types/stages), first write the authoritative source
  module name; if you cannot name it, you have not investigated.
- Add tests according to [test-specification](../test-specification.md); when changing IR/corpus
  behavior, update the baseline in the same commit.
- Documentation should state only current facts; leave design rationale and rejected alternatives in
  commit messages or discussions.

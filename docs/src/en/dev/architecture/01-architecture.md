# Compiler Architecture and Routing

> This document describes the compiler's current layering, directory responsibilities, feature
> routing, and L1 stage contracts. For frontend details, see [02-frontend.md](02-frontend.md), and
> for the IR and acceptance criteria, see [03-ir-and-criteria.md](03-ir-and-criteria.md). The
> four-layer model itself is described in
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).

## Dependency Direction

| Rule                                                                                               | Check                          |
| -------------------------------------------------------------------------------------------------- | ------------------------------ |
| Dependencies flow only downward: L1 → L2/L3/L4, L2 → data domain, L3 → data domain, L4 independent | `scripts/ci/check-boundary.py` |
| L2 (lexer/parser) must not `use` L3/L4                                                             | `check-boundary.py` B2         |
| L3/L4 must not `use` the L2 lexer/parser                                                           | `check-boundary.py` B3         |
| `include!` is forbidden                                                                            | `check-boundary.py` B1         |
| Opcode constants may only be defined in `src/middle/bytecode/opcode.rs`                            | `check-boundary.py` B5         |
| Peripheral tools (formatter / lsp / repl / package / util) consume only the `pub` APIs of L1–L4    | `check-boundary.py`            |
| Cross-layer `pub(crate)` leakage may only decrease, never increase                                 | `check-boundary.py` baseline   |

The only valid L2-to-L3 interface is **injection**: the parser depends only on the `TypeEnvProbe`
trait in `parser/probe.rs`, whose implementation is provided by L3 at the entry point.

## Directory Responsibilities

| Directory                                                 | Responsibility                                                                                                                                                                                                                       | Not Included                                               |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------- |
| `src/ast/`                                                | Sole carrier of AST and syntactic types; constructed by L2 and consumed by L3                                                                                                                                                        | Type checking, evaluation, IR                              |
| `src/driver/`                                             | L1: `Stage` / `Program` / `Driver` / obligation settlement / diagnostic aggregation                                                                                                                                                  | Concrete language semantics                                |
| `src/frontend/core/lexer/`                                | Lexing: tokens, literals, spans                                                                                                                                                                                                      | Syntactic structure, types                                 |
| `src/frontend/core/parser/`                               | Parsing: Pratt expressions, statements/declarations, error recovery, `Type` syntax                                                                                                                                                   | Type checking, name resolution                             |
| `src/frontend/core/types/`                                | `MonoType` working representation, substitution/solving, constant evaluation, type table                                                                                                                                             | Parser/AST construction                                    |
| `src/frontend/core/sema/`                                 | Type checking, inference, checkers, refinement/termination/ownership layers, proofs                                                                                                                                                  | IR construction                                            |
| `src/frontend/module/`                                    | Module discovery, registry, role classification, import/export resolution                                                                                                                                                            | Type semantics                                             |
| `src/middle/ir/`                                          | SSA IR definitions, validators, snapshots                                                                                                                                                                                            | AST semantics                                              |
| `src/middle/lower/`                                       | Sole construction path from AST → ModuleIR                                                                                                                                                                                           | Type checking                                              |
| `src/middle/passes/`                                      | Monomorphization, DCE, codegen                                                                                                                                                                                                       | IR definitions                                             |
| `src/middle/bytecode/`                                    | Bytecode format, opcode table, `.42` serialization                                                                                                                                                                                   | Execution strategy                                         |
| `src/middle/dep_core/`                                    | Π/Σ core prototype: core terms/types/contexts, defeq, elaboration, inductive families, proof-term checking (RFC-011c; Verification Core Design Outline A-01 through A-10). Exported via `pub mod`; no production call sites yet      | Production type-checking path, `MonoType`/HM determination |
| `src/middle/dep_bridge/`                                  | Migration interface from frontend types to the dependency core (Verification Core Design Outline A-05); no production call sites yet                                                                                                 | Type-checking rules                                        |
| `src/middle/verification/`                                | Verification-layer prototype: obligations, `LogicSignature`, certificates, producer candidates, kernel skeleton (RFC-027b; Verification Core Design Outline C-01 through C-04). Exported via `pub mod`; no production call sites yet | Production decision path, diagnostic emission              |
| `src/backends/`                                           | Interpreter, runtime, FFI                                                                                                                                                                                                            | Compile-time semantics                                     |
| `src/std/`                                                | Standard library source code and interface table                                                                                                                                                                                     | Compiler-internal representations                          |
| `src/util/`                                               | Shared infrastructure such as diagnostic code tables, diagnostic emission, and logging                                                                                                                                               | Compile-stage logic                                        |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | Peripheral tools                                                                                                                                                                                                                     | Compile-stage implementations                              |
| `tools/`                                                  | Standalone gate/generation tools (type-tables, code-tables, etc.)                                                                                                                                                                    | Compiler runtime                                           |

## Feature Routing Table

| Item to Add/Change                    | Primary Change Point                                                                      | Related Change Points                                                                          | Criterion                              |
| ------------------------------------- | ----------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------- | -------------------------------------- |
| An operator or precedence level       | Single table in `parser/pratt/precedence.rs`                                              | Lexer token, `ast::BinOp`, SPEC, `parser/tests/associativity.rs`                               | C5 (snapshot + diagnostics + behavior) |
| A literal                             | `lexer/literals.rs` and token                                                             | Parser consumption sites, diagnostic codes, corpus                                             | C5                                     |
| A syntactic construct                 | `parser/statements/` or `pratt/`                                                          | `ast` node, `sema` consumer, formatter, LSP syntax tree                                        | C5                                     |
| A type form                           | `ast::Type` + parser type syntax                                                          | `types/mono.rs` (→ `MonoType`), `sema`, [02-frontend](02-frontend.md)                          | C3 or C5                               |
| Type-checking rule                    | `sema/inference/` or `sema/checker/`                                                      | `MonoType`, diagnostic codes, direct-drive tests                                               | C3/C4                                  |
| A diagnostic code                     | `src/util/diagnostic/codes/`                                                              | `locales/*.json`, RFC-013, generated pages, test assertions                                    | Per RFC-013                            |
| A compilation stage or stage ordering | `driver/stage.rs` + `driver/arms.rs`                                                      | Exhaustive `match` in `Driver`, obligation ledger, §Obligation Ledger section of this document | C2                                     |
| A cross-stage obligation              | `TypeCheckResult` + `driver/obligations.rs` + §Obligation Fields section of this document | Delivery point `driver/arms.rs`, consumption points, `check-obligations.py`                    | C2                                     |
| IR instruction/construct              | `middle/ir/ir.rs`                                                                         | `lower`, `codegen`, `verify`, snapshots                                                        | C4                                     |
| Bytecode format field                 | `middle/bytecode/file.rs`                                                                 | `codegen`, interpreter, `.42` version                                                          | C4                                     |
| Standard-library function             | `src/std/` source + `std/yx_sources.rs`                                                   | Interface table, documentation, corpus                                                         | Behavior test                          |
| LSP capability                        | `src/lsp/`                                                                                | `DriverOutcome.semantic_db`, §Stage Model section of this document                             | Direct-drive test                      |
| A gate/generator                      | `scripts/ci/` or `tools/`                                                                 | CI and the criterion wording in this document and [03-ir-and-criteria](03-ir-and-criteria.md)  | Gate self-check                        |

## Stage Model

The set of compilation stages is **exhaustively enumerable**: adding a stage requires adding a
`Stage` variant, and the exhaustive `match` in `Driver::dispatch` forces it to be handled at compile
time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order according
to data dependencies:

```text
VendorConsistency → Discovery → Parsing → Registry → RoleClassification
→ Typecheck → DeadCodeAnalysis → ProofExecution → GlobalSlotAlloc
→ IrGeneration → Linking → Monomorphization
```

`StageScope` declares the execution granularity of each stage:

- `PerModule`: Executed once per compilation unit.
- `Project`: Executed once per project; `dispatch` structurally guarantees that it runs only once.

The stage implementations themselves are dispatched by stage name in `src/driver/arms.rs`; `Driver`
is responsible only for ordering, skipping, and failure propagation.

## Program and Entry Point

`src/driver/program.rs` describes a compilation as a `Program`:

| `ProgramKind`    | Purpose                                              |
| ---------------- | ---------------------------------------------------- |
| `SingleFile`     | Single-file `run`                                    |
| `MultiFile`      | Multi-file project `run`                             |
| `Check`          | `yaoxiang check` (diagnostics only; no execution)    |
| `Lsp`            | Compilation for LSP requests                         |
| `Embedded`       | Internal compilation, such as compiling embedded std |
| `WasmPlayground` | wasm playground                                      |

`ProgramKind::stages()` is the sole source of the stage table; callers cannot freely supply arrays.
`Aggregation` determines the diagnostic aggregation mode: `FailFast` is used for compilation paths,
while `CollectAll` is used for `check` and LSP.

`Driver` is the only place that interprets `Program`; cross-stage diagnostic aggregation and
exit-code determination are performed in `src/driver/diagnostics.rs`.

## Skipping and Failure

A stage may be skipped because of an upstream failure or because it is disabled by configuration.
The reason is recorded in `SkipReason`:

- `UpstreamFailed`: The upstream stage failed, so this stage did not run.
- `ConfigDisabled`: Disabled by configuration, such as a mono depth or switch.
- `NoObligations`: There is no data to process (skipping does not mean discarding).

Skipping must be **explicitly recorded**; disguising “it ran” with an empty result is forbidden.

## Obligation Ledger

The fields of `TypeCheckResult` fall into two categories:

1. **Cross-stage obligation fields**: The producer must deliver them, and the consumer must read
   them.
2. **Non-obligation fields**: They do not constitute cross-stage contracts, and each field's
   rationale is recorded individually (diagnostic channel, in-tree fact, existing read with no
   declared contract, etc.).

The union of the two categories must exactly equal all fields in the struct. Three locations must
agree exactly:

- The `INVENTORY` in `src/driver/obligations.rs`;
- The `TypeCheckResult` field definitions in `src/frontend/core/sema/types.rs`;
- The §Obligation Fields table in this document (the header declares the count).

`scripts/ci/check-obligations.py` performs two-way reconciliation: adding a field without
registering it, deleting a field without synchronizing it, or drift between the table and the code
all fail immediately. The criterion is anchored to the field set and actual reads, rather than line
numbers.

### Delivery and Settlement

Obligations are delivered at the producer (`deliver`) and read at the consumer. `Driver::run` calls
`assert_drained` once at the end of the stage table to settle them. The following cases pass:

- The obligation is empty.
- The consumer stage is not in this `ProgramKind`'s stage table.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation was delivered, and the consumption ledger contains no unconsumed keys.

All other cases produce `W1090`, with emission severity `Severity::Error`. The code remains in the W
family: the same fact must not have two codes, and the severity is explicitly specified by the
settlement point.

`ReleasePlan` and `overload_resolutions` additionally carry a consumption ledger
(`ConsumptionLedger`). It is keyed by `PlanId` (the structural identity of a statement/call site),
and reading an entry records its consumption. If unconsumed keys remain after a compilation run,
`W1090` is produced. The audit surface `DriverOutcome.obligations` provides settlement details on
every run.

### Obligation Fields: 17 Fields for Which Production Is a Contract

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

| Field                     | Why It Is Not a Cross-Stage Obligation                                     |
| ------------------------- | -------------------------------------------------------------------------- |
| `module_name`             | Compilation-unit identity metadata; zero hits in `src/middle`              |
| `diagnostics`             | Error diagnostic channel, not a “production is a contract” field           |
| `bindings`                | Cross-stage reads exist, but no contract is declared                       |
| `local_var_types`         | Local type table used for diagnostic rendering                             |
| `semantic_db`             | Consumed by LSP and exposed externally through `DriverOutcome.semantic_db` |
| `trait_table`             | Cross-stage reads exist, but the documentation declares no contract        |
| `warnings`                | Warning diagnostic channel                                                 |
| `method_def_ir_names`     | Per-declaration mapping; a miss results in `E3005`, leaving no silent path |
| `interface_impl_registry` | In-tree fact, consumed within the phase                                    |
| `type_identity_index`     | Identity index snapshot; no production cross-stage consumers               |

## Diagnostics and Exit Codes

- Error diagnostics come from each stage's `Diagnostic` set and are aggregated by
  `driver/diagnostics.rs`.
- `Aggregation::FailFast`: The first error aborts all subsequent stages; `CollectAll`: All errors
  are collected before a decision is made.
- The exit code is determined by diagnostic severity: any `Severity::Error` results in a non-zero
  exit code; `W1090` has error severity, so triggering it counts toward the error total.
- Warnings do not change the exit code, but are included in the diagnostic surface exposed by LSP /
  `check`.

## Extension Checklist

- Before adding a concept, first prove that it cannot be expressed by existing concepts + parameters
  (prohibition 1 in coding-rules).
- The same behavior must not have a second implementation or a second set of synonymous tables; when
  a parallel representation already exists, converge the representations before adding the feature.
- When adding cross-layer data flow, ask “Who produces it? Who consumes it? At which layer is it
  consumed?” Data that is produced but has no consumer is an obligation or a dead field.
- Before changing a table (error code/opcode/type/stage), first write down the authoritative source
  module name; if you cannot, you have not investigated.
- Add new tests according to [test-specification](../test-specification.md); when changing IR/corpus
  behavior, update the baseline in the same commit.
- Documentation should state only current facts; keep design rationale and rejected alternatives in
  commit messages or discussions.

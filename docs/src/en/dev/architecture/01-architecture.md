# Compiler Architecture and Routing

> This document describes the compiler’s current layering, directory responsibilities, feature
> routing, and L1 stage contract. For frontend details, see [02-frontend.md](02-frontend.md), and
> for the IR and acceptance criteria, see [03-ir-and-criteria.md](03-ir-and-criteria.md). The
> four-layer model itself is described in
> [RFC-039](../../rfc/accepted/039-compiler-architecture.md).

## Dependency Direction

| Rule                                                                                                      | Check                          |
| --------------------------------------------------------------------------------------------------------- | ------------------------------ |
| Dependencies flow only downward: L1 → L2/L3/L4, L2 → data domain, L3 → data domain, and L4 is independent | `scripts/ci/check-boundary.py` |
| L2 (lexer/parser) must not `use` L3/L4                                                                    | `check-boundary.py` B2         |
| L3/L4 must not `use` L2’s lexer/parser                                                                    | `check-boundary.py` B3         |
| `include!` is prohibited                                                                                  | `check-boundary.py` B1         |
| opcode constants may only be defined in `src/middle/bytecode/opcode.rs`                                   | `check-boundary.py` B5         |
| Peripheral tools (formatter / lsp / repl / package / util) consume only the `pub` APIs of L1–L4           | `check-boundary.py`            |
| Cross-layer `pub(crate)` leakage may only decrease, never increase                                        | `check-boundary.py` baseline   |

The legal interface from L2 to L3 is **injection**: the parser depends only on the `TypeEnvProbe`
trait in `parser/probe.rs`, and L3 provides its implementation at the entry point.

## Directory Responsibilities

| Directory                                                 | Responsibility                                                                                                                                                                                                                       | Does not contain                                            |
| --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------- |
| `src/ast/`                                                | The sole carrier of AST and syntactic types; constructed by L2 and consumed by L3                                                                                                                                                    | Type checking, evaluation, IR                               |
| `src/driver/`                                             | L1: `Stage` / `Program` / `Driver` / obligation settlement / diagnostic aggregation                                                                                                                                                  | Concrete language semantics                                 |
| `src/frontend/core/lexer/`                                | Lexing: tokens, literals, spans                                                                                                                                                                                                      | Syntactic structure, types                                  |
| `src/frontend/core/parser/`                               | Parsing: Pratt expressions, statements/declarations, error recovery, `Type` syntax                                                                                                                                                   | Type checking, name resolution                              |
| `src/frontend/core/types/`                                | Working representation of `MonoType`, substitution/solving, constant evaluation, type tables                                                                                                                                         | Parser/AST construction                                     |
| `src/frontend/core/sema/`                                 | Type checking, inference, checkers, refinement/termination/ownership layers, proofs                                                                                                                                                  | IR construction                                             |
| `src/frontend/module/`                                    | Module discovery, registries, role classification, import/export resolution                                                                                                                                                          | Type semantics                                              |
| `src/middle/ir/`                                          | SSA IR definitions, validators, snapshots                                                                                                                                                                                            | AST semantics                                               |
| `src/middle/lower/`                                       | The only construction path from AST to ModuleIR                                                                                                                                                                                      | Type checking                                               |
| `src/middle/passes/`                                      | Monomorphization, DCE, codegen                                                                                                                                                                                                       | IR definitions                                              |
| `src/middle/bytecode/`                                    | Bytecode format, opcode tables, `.42` serialization                                                                                                                                                                                  | Execution strategies                                        |
| `src/middle/dep_core/`                                    | Π/Σ core prototype: core terms/types/contexts, defeq, elaboration, inductive families, proof-term checking (RFC-011c; Verification Core Design Outline A-01 through A-10). Exported via `pub mod`; no production call sites yet      | Production type-checking paths, `MonoType`/HM determination |
| `src/middle/dep_bridge/`                                  | Migration interface from frontend types to the dependency core (Verification Core Design Outline A-05); no production call sites yet                                                                                                 | Type-checking rules                                         |
| `src/middle/verification/`                                | Verification-layer prototype: obligations, `LogicSignature`, certificates, producer candidates, kernel skeleton (RFC-027b; Verification Core Design Outline C-01 through C-04). Exported via `pub mod`; no production call sites yet | Production decision paths, diagnostic emission              |
| `src/backends/`                                           | Interpreters, runtimes, FFI                                                                                                                                                                                                          | Compile-time semantics                                      |
| `src/std/`                                                | Standard library source and interface tables                                                                                                                                                                                         | Compiler internal representations                           |
| `src/util/`                                               | Shared infrastructure such as diagnostic code tables, diagnostic emission, and logging                                                                                                                                               | Compilation-stage logic                                     |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | Peripheral tools                                                                                                                                                                                                                     | Compilation-stage implementations                           |
| `tools/`                                                  | Standalone gate/generation tools (type-tables, code-tables, etc.)                                                                                                                                                                    | Compiler runtime                                            |

## Feature Routing Table

| What to add/change                    | Primary change point                                                              | Related change points                                                                                            | Criterion                              |
| ------------------------------------- | --------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | -------------------------------------- |
| An operator or precedence             | Single table in `parser/pratt/precedence.rs`                                      | Lexer token, `ast::BinOp`, SPEC, `parser/tests/associativity.rs`                                                 | C5 (snapshot + diagnostics + behavior) |
| A kind of literal                     | `lexer/literals.rs` and token                                                     | Parser consumption points, diagnostic codes, corpus                                                              | C5                                     |
| A syntactic construct                 | `parser/statements/` or `pratt/`                                                  | `ast` node, `sema` consumer, formatter, LSP syntax tree                                                          | C5                                     |
| A type form                           | `ast::Type` + parser type syntax                                                  | `types/mono.rs` (→ `MonoType`), `sema`, [02-frontend](02-frontend.md)                                            | C3 or C5                               |
| Type-checking rules                   | `sema/inference/` or `sema/checker/`                                              | `MonoType`, diagnostic codes, direct-driver tests                                                                | C3/C4                                  |
| A diagnostic code                     | `src/util/diagnostic/codes/`                                                      | `locales/*.json`, RFC-013, generated pages, test assertions                                                      | Per RFC-013                            |
| A compilation stage or stage ordering | `driver/stage.rs` + `driver/arms.rs`                                              | Exhaustive `Driver` match, obligation ledger, §Obligation Ledger in this document                                | C2                                     |
| A cross-stage obligation              | `TypeCheckResult` + `driver/obligations.rs` + §Obligation Fields in this document | Delivery point `driver/arms.rs`, consumption point, `check-obligations.py`                                       | C2                                     |
| IR instruction/structure              | `middle/ir/ir.rs`                                                                 | `lower`, `codegen`, `verify`, snapshots                                                                          | C4                                     |
| Bytecode format field                 | `middle/bytecode/file.rs`                                                         | `codegen`, interpreter, `.42` version                                                                            | C4                                     |
| Standard library function             | `src/std/` source + `std/yx_sources.rs`                                           | Interface table, documentation, corpus                                                                           | Behavior test                          |
| LSP capability                        | `src/lsp/`                                                                        | `DriverOutcome.semantic_db`, §Stage Model in this document                                                       | Direct-driver test                     |
| A gate/generator                      | `scripts/ci/` or `tools/`                                                         | CI, the wording of the criteria in this document and [03-ir-and-criteria](03-ir-and-criteria.md), gate self-test | Gate self-test                         |

## Stage Model

Compilation stages form an **exhaustive enumeration**: adding a stage requires adding a `Stage`
variant, and the exhaustive `match` in `Driver::dispatch` enforces handling at compile time.

`src/driver/stage.rs` defines 12 stages, and `Stage::ALL` is arranged in topological order according
to data dependencies:

```text
VendorConsistency → Discovery → Parsing → Registry → RoleClassification
→ Typecheck → DeadCodeAnalysis → ProofExecution → GlobalSlotAlloc
→ IrGeneration → Linking → Monomorphization
```

`StageScope` declares the execution granularity of each stage:

- `PerModule`: executed once per compilation unit.
- `Project`: executed once per project; `dispatch` structurally guarantees that it runs only once.

Each stage’s implementation is dispatched by stage name in `src/driver/arms.rs`; the `Driver` is
responsible only for ordering, skipping, and failure propagation.

## Program and Entry Points

`src/driver/program.rs` describes a single compilation as a `Program`:

| `ProgramKind`    | Purpose                                           |
| ---------------- | ------------------------------------------------- |
| `SingleFile`     | Single-file `run`                                 |
| `MultiFile`      | Multi-file project `run`                          |
| `Check`          | `yaoxiang check` (diagnostics only, no execution) |
| `Lsp`            | Compilation for LSP requests                      |
| `Embedded`       | Internal compilation, such as embedded std        |
| `WasmPlayground` | Wasm playground                                   |

`ProgramKind::stages()` is the sole source of the stage table; callers cannot pass arbitrary arrays.
`Aggregation` determines how diagnostics are aggregated: `FailFast` is used for compilation paths,
while `CollectAll` is used for `check` and LSP.

The `Driver` is the only component that interprets a `Program`; cross-stage diagnostic aggregation
and exit-code determination are handled in `src/driver/diagnostics.rs`.

## Skipping and Failure

Stages may be skipped because an upstream stage failed or configuration disabled them, and the
reason is recorded in `SkipReason`:

- `UpstreamFailed`: The upstream stage failed; this stage did not run.
- `ConfigDisabled`: Disabled by configuration (such as mono depth/switches).
- `NoObligations`: There is no data to process (skipping does not mean discarding).

Skipping must be **explicitly recorded**; an empty result must never be used to pretend that the
stage ran.

## Obligation Ledger

`TypeCheckResult` has two categories of fields:

1. **Cross-stage obligation fields**: the producer must deliver them, and the consumer must read
   them.
2. **Non-obligation fields**: they do not constitute cross-stage contracts; each must have a
   registered rationale (diagnostic channel, tree-internal fact, existing reads without a declared
   contract, etc.).

The union of the two categories must exactly equal all fields in the struct. Three locations must
agree exactly:

- The `INVENTORY` in `src/driver/obligations.rs`;
- The `TypeCheckResult` field definitions in `src/frontend/core/sema/types.rs`;
- The §Obligation Fields section in this document (with the count stated in its heading).

`scripts/ci/check-obligations.py` performs a bidirectional reconciliation: adding a field without
registering it, deleting a field without synchronizing it, or drift between the table and the code
all cause an immediate failure. The criterion is anchored to the field set and actual reads, not to
line numbers.

### Delivery and Settlement

Obligations are delivered (`deliver`) at the producer and read at the consumer. `Driver::run` calls
`assert_drained` once at the end of the stage table to settle them. The following cases pass:

- There are no obligations.
- The consumer stage is not in this `ProgramKind`’s stage table.
- The consumer stage was skipped (`UpstreamFailed` / `ConfigDisabled`).
- The obligation was delivered, and the consumption ledger contains no unconsumed keys.

All other cases produce W1090 with emission severity `Severity::Error`. The code remains in the W
family: a single fact must not be assigned two codes; severity is explicitly specified at the
settlement point.

`ReleasePlan` and `overload_resolutions` also carry a `ConsumptionLedger`, keyed by `PlanId` (the
structural identity of a statement or call site). Reading an entry counts as consumption; after a
compilation run, any remaining unconsumed key produces W1090. The audit surface
`DriverOutcome.obligations` provides settlement details on every run.

### Obligation Fields: 16 “Output Is a Contract” Fields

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

### Non-Obligation Fields

| Field                     | Why it is not a cross-stage obligation                                      |
| ------------------------- | --------------------------------------------------------------------------- |
| `module_name`             | Compilation-unit identity metadata; zero hits in `src/middle`               |
| `diagnostics`             | Error diagnostic channel; not an “output is a contract” field               |
| `bindings`                | Read across stages, but no contract has been declared                       |
| `local_var_types`         | Local type table for diagnostic rendering                                   |
| `semantic_db`             | Consumed in LSP and exposed through `DriverOutcome.semantic_db`             |
| `trait_table`             | Cross-stage reads exist, but the documentation declares no contract         |
| `warnings`                | Warning diagnostic channel                                                  |
| `method_def_ir_names`     | Per-declaration mapping; a miss yields `E3005`, and there is no silent path |
| `interface_impl_registry` | Tree-internal fact, consumed within the phase                               |
| `type_identity_index`     | Identity-index snapshot; no production cross-stage consumers                |

## Diagnostics and Exit Codes

- Error diagnostics come from each stage’s `Diagnostic` collection and are aggregated by
  `driver/diagnostics.rs`.
- `Aggregation::FailFast`: abort subsequent stages at the first error; `CollectAll`: collect all
  errors before deciding.
- The exit code is determined by diagnostic severity: the presence of `Severity::Error` means a
  nonzero exit; W1090 is error-level, so triggering it counts toward the error total.
- Warnings do not affect the exit code, but are included in the diagnostic surface for LSP /
  `check`.

## Extension Checklist

- Before introducing a new concept, first prove that it cannot be expressed using existing concepts
  plus parameters (coding-rules prohibition #1).
- The same behavior must not have a second implementation or a second set of synonymous tables; when
  parallel representations already exist, converge them before adding functionality.
- When adding cross-layer data flow, ask “Who produces it, who consumes it, and at which layer is it
  consumed?”; output with no consumer is either an obligation or a dead field.
- Before changing a table (error codes/opcodes/types/stages), first write down the authoritative
  source module; if you cannot, you have not investigated.
- New tests follow [test-specification](../test-specification.md); changes to IR or corpus behavior
  update the baseline in the same commit.
- Documentation should state only current facts; keep design rationale and rejected alternatives in
  commit messages or discussions.

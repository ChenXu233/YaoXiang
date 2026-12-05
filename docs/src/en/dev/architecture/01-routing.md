# Feature Routing and Directory Responsibilities

> This article answers “What needs to be changed when adding a feature?” The content follows the
> repository's **current** directories and gates; it contains no implementation plan, historical
> mapping, or deprecated approaches. For the four-layer model, stage contracts, and criteria tiers,
> see [RFC-039](../../rfc/accepted/039-compiler-architecture.md).

## Dependency Direction

| Rule                                                                                                   | Check                          |
| ------------------------------------------------------------------------------------------------------ | ------------------------------ |
| Dependencies only point downward: L1 → L2/L3/L4, L2 → data domain, L3 → data domain, L4 is independent | `scripts/ci/check-boundary.py` |
| L2 (lexer/parser) must not `use` L3/L4                                                                 | `check-boundary.py` B2         |
| L3/L4 must not `use` the L2 lexer/parser                                                               | `check-boundary.py` B3         |
| `include!` is prohibited                                                                               | `check-boundary.py` B1         |
| Opcode constants may only be defined in `src/middle/bytecode/opcode.rs`                                | `check-boundary.py` B5         |
| Peripheral tools (formatter / lsp / repl / package / util) consume only the `pub` APIs of L1–L4        | `check-boundary.py`            |
| Cross-layer `pub(crate)` leakage may only decrease, never increase                                     | `check-boundary.py` baseline   |

The only legal interface from L2 to L3 is **injection**: the parser depends only on the
`TypeEnvProbe` trait in `parser/probe.rs`, with the implementation provided by L3 at the entry
point.

## Directory Responsibilities

| Directory                                                 | Responsibility                                                                               | What Does Not Belong Here         |
| --------------------------------------------------------- | -------------------------------------------------------------------------------------------- | --------------------------------- |
| `src/ast/`                                                | The sole home for the AST and syntactic types; constructed by L2 and consumed by L3          | Type checking, evaluation, IR     |
| `src/driver/`                                             | L1: `Stage` / `Program` / `Driver` / obligation settlement / diagnostic aggregation          | Concrete language semantics       |
| `src/frontend/core/lexer/`                                | Lexical analysis: tokens, literals, spans                                                    | Syntactic structures, types       |
| `src/frontend/core/parser/`                               | Syntax: Pratt expressions, statements/declarations, error recovery, `Type` syntax            | Type checking, name resolution    |
| `src/frontend/core/types/`                                | Working representation of `MonoType`, substitution/solving, constant evaluation, type tables | Parser/AST construction           |
| `src/frontend/core/sema/`                                 | Type checking, inference, checkers, refinement/termination/ownership layers, proofs          | IR construction                   |
| `src/frontend/module/`                                    | Module discovery, registries, role classification, import/export resolution                  | Type semantics                    |
| `src/middle/ir/`                                          | SSA IR definitions, verifier, snapshots                                                      | AST semantics                     |
| `src/middle/lower/`                                       | The sole construction path from AST → ModuleIR                                               | Type checking                     |
| `src/middle/passes/`                                      | Monomorphization, DCE, codegen                                                               | IR definitions                    |
| `src/middle/bytecode/`                                    | Bytecode format, opcode table, `.42` serialization                                           | Execution strategy                |
| `src/backends/`                                           | Interpreter, runtime, FFI                                                                    | Compile-time semantics            |
| `src/std/`                                                | Standard library source and interface tables                                                 | Compiler internal representations |
| `src/util/`                                               | Shared facilities such as diagnostic code tables, diagnostic emission, and logging           | Compiler stage logic              |
| `src/lsp/`, `src/formatter/`, `src/repl/`, `src/package/` | Peripheral tools                                                                             | Compiler stage implementations    |
| `tools/`                                                  | Standalone gates/generation tools (type-tables, code-tables, etc.)                           | Compiler runtime                  |

## Feature Routing Table

| What to Add/Change                 | Primary Change Point                                                      | Related Change Points                                                         | Criteria                               |
| ---------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | -------------------------------------- |
| An operator or precedence level    | Single table in `parser/pratt/precedence.rs`                              | Lexer token, `ast::BinOp`, SPEC, `parser/tests/associativity.rs`              | C5 (snapshot + diagnostics + behavior) |
| A literal kind                     | `lexer/literals.rs` and token                                             | Parser consumption point, diagnostic code, corpus                             | C5                                     |
| A syntactic construct              | `parser/statements/` or `pratt/`                                          | `ast` node, `sema` consumer, formatter, LSP syntax tree                       | C5                                     |
| A type form                        | `ast::Type` + `parser` type syntax                                        | `types/lower.rs` (→ `MonoType`), `sema`, `03`                                 | C3 or C5                               |
| Type-checking rule                 | `sema/inference/` or `sema/checker/`                                      | `MonoType`, diagnostic code, direct-drive test                                | C3/C4                                  |
| A diagnostic code                  | `src/util/diagnostic/codes/`                                              | `locales/*.json`, RFC-013, generated page, test assertions                    | Per RFC-013                            |
| A compiler stage or stage ordering | `driver/stage.rs` + `driver/arms.rs`                                      | Exhaustive `match` on `Driver`, obligation ledger, `02`                       | C2                                     |
| A cross-stage obligation           | `TypeCheckResult` + `driver/obligations.rs` + `02` obligation-field table | Delivery point in `driver/arms.rs`, consumption point, `check-obligations.py` | C2                                     |
| IR instruction/structure           | `middle/ir/ir.rs`                                                         | `lower`, `codegen`, `verify`, snapshot                                        | C4                                     |
| Bytecode format field              | `middle/bytecode/file.rs`                                                 | `codegen`, interpreter, `.42` version                                         | C4                                     |
| Standard library function          | Source in `src/std/` + `std/yx_sources.rs`                                | Interface table, documentation, corpus                                        | Behavior test                          |
| LSP capability                     | `src/lsp/`                                                                | `DriverOutcome.semantic_db`, `02 §4.6`                                        | Direct-drive test                      |
| A gate/generator                   | `scripts/ci/` or `tools/`                                                 | CI, criteria wording in 02/07                                                 | Gate self-test                         |

## Extension Checklist

- First prove that a new concept cannot be expressed through existing concepts + parameters
  (coding-rules prohibition 1).
- The same behavior must not have a second implementation or a second set of synonymous tables; when
  parallel representations already exist, converge them before adding functionality.
- When adding a cross-layer data flow, ask “Who produces it, who consumes it, and at which layer is
  it consumed?” Something produced without a consumer is an obligation or a dead field.
- Before changing a table (error codes/opcode/types/stages), first write down the authoritative
  source module name; if you cannot, you have not done the research.
- Add tests according to [test-specification](../test-specification.md); when changing IR/corpus
  behavior, update the baseline in the same commit.
- Documentation should describe only current facts; leave design rationale and rejected approaches
  in the commit message or discussions.

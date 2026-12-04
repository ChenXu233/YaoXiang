# Feature Routing and Dependency Standards

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). It
> defines the **module boundaries, dependency directions, target directory structure, feature
> routing tables, and anti-regression mechanisms** within the four-layer model.
>
> The four-layer model itself, glossary, execution phases, and acceptance criteria are covered in
> the main RFC-039 text. See the remaining documents in this directory for detailed layer designs.

## Dependency Direction Standards

The following rules are enforced by CI checks (see
[Anti-Regression Mechanism](08-maintenance-mechanism.md)):

| Rule                                                                | Enforcement                                                                                                                  | Current Status                                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `include!` is prohibited                                            | `grep -rn 'include!' src/` must return 0                                                                                     | 0 occurrences (eliminated in 5.1: `checker.rs` was changed to use a real `mod`)                                                                                                                                                                                               |
| L2 must not `use` L3                                                | `check-boundary.py` B2: scans `use ...(sema\|types\|middle\|backends)` in `src/frontend/core/{lexer,parser}/` and `src/ast/` | **0 occurrences** (cleared after the operator specification in WBS 6.4.3 was changed to an injected probe; sole exemption = the two `// reason:` occurrences in `pratt/tests/operator_sources.rs`—the same-source cross-validation in 8.3.1 requires sema specification data) |
| L3/L4 must not `use` L2                                             | Scans `use ...frontend::{lexer,parser,module}` in `sema/`, `proof/`, `middle/`, and `backends/`                              | Currently 0; the baseline is 0 (AST is a top-level domain and therefore requires no exemption clause)                                                                                                                                                                         |
| L4 must not reference L1/L2 in reverse                              | `check-boundary.py` B3: scans `use ...frontend::core::{lexer,parser}` in L3/L4 directories                                   | Baseline 0 (the `lexer::tokens` data path and test directories are exempt)                                                                                                                                                                                                    |
| The opcode vocabulary has exactly one owner: `middle/bytecode/`     | `check-boundary.py` B5: scans all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`   | Complete (the D1 6.7.1b migration is settled: 79 constants have a single owner, and a definition in any other location is a violation)                                                                                                                                        |
| `pub(crate)` cross-layer leaks may decrease but must never increase | Counted and folded into the baseline file                                                                                    | Cross-layer leaks still exist; the current count is reported by `scripts/ci/check-boundary.py` (total + per-directory counts)                                                                                                                                                 |
| Hard-coded type/predicate names are prohibited                      | `check-boundary.py` B6: scans string literals containing built-in type names in `src/frontend/core/{parser}/` and `src/ast/` | 0 occurrences (cleared in 6.6.9: the closed set was removed with `BuiltinProbe`, and `CONST_PARAM_TYPES` was moved back to L3, where it is answered through an injected probe)                                                                                                |

## Target Directory Structure (After Construction Is Complete)

The following is the shape after **all construction phases are complete**, not the goal of the first
step. The mapping table below shows the gap between the current and target forms.

```
src/
├── driver/                        # L1 orchestration: the sole decision point
│   ├── mod.rs                     #   Driver, run()
│   ├── stage.rs                   #   Stage enum (exhaustively matchable) + StageScope
│   ├── program.rs                 #   Program: SingleFile / MultiFile / Check / Lsp / Embedded / WasmPlayground
│   ├── obligations.rs             #   Obligations ledger + assert_drained()
│   ├── unit.rs                    #   Unit: a single compilation unit (path + source + tokens + ast + type_result + ir)
│   └── diagnostics.rs             #   Cross-stage diagnostic aggregation + exit-code determination
│
├── frontend/                      # L2 lexing and parsing
│   ├── lexer/                     #   Declarative: numbers unified as scan_radix(base),
│   │   ├── mod.rs                 #     sole escape-decoding implementation (merge the three copies in literals.rs)
│   │   ├── number.rs              #     replaces four identical line-by-line radix scanners
│   │   ├── escape.rs              #     sole escape decoder
│   │   ├── string.rs              #     strings / multiline strings
│   │   ├── fstring.rs             #     f-string; interpolation now advances toward the parser instead of nesting tokenize
│   │   └── token.rs               #     TokenKind (single source)
│   ├── parser/                    #   Grammar-driven: one precedence table, no bare magic numbers
│   │   ├── mod.rs                 #     parse_module
│   │   ├── grammar/               #     grammar definitions (added after the grammar-driven migration)
│   │   ├── pattern.rs             #     parse_pattern + expr_to_pattern
│   │   └── error.rs               #     synchronize() + Error placeholder node
│   └── module/                    #   Multi-file: discovery / registry / roles
│       ├── mod.rs
│       ├── registry.rs            #     ModuleRegistry
│       ├── resolver.rs            #     Resolver
│       ├── roles.rs               #     Script / Bin / Lib / Test / Internal
│       ├── consistency.rs         #     lock / vendor consistency (merge the current ~60 lines of near-duplicate code)
│       └── discover.rs            #     discovery strategy that traces use references
│
├── ast/                           # Sole AST + sole type carrier (top-level domain, peer to parser; see 03)
│   ├── mod.rs
│   ├── expr.rs                    #   Expr (after consolidation; see 03 for handling dead variants)
│   ├── stmt.rs                    #   StmtKind (remove signature_params)
│   ├── type_.rs                   #   Sole type structure Type + NameKind (26 → consolidated variant set)
│   └── pattern.rs
│
├── sema/                          # L3 upper half: types and static analysis (currently typecheck/)
│   ├── types/                     #   MonoType working representation + solving (see the two roles in 03)
│   │   ├── mod.rs
│   │   ├── repr.rs                #     MonoType definition (working representation)
│   │   ├── universe.rs            #     UniverseLevel (currently inside mono.rs)
│   │   ├── infer.rs               #     inference entry point
│   │   ├── solver.rs              #     unify / substitute
│   │   └── eval/                  #     constant evaluation (including the sole const_data)
│   │       ├── mod.rs
│   │       ├── const_data.rs      #     sole ConstExpr; sole source of operators (merge the two existing sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   expression / statement inference
│   │   ├── mod.rs                 #     StatementChecker location
│   │   ├── call/                  #     split infer_call_expr (see the split axes in 03/04)
│   │   │   ├── mod.rs             #       dispatch by "callee shape"
│   │   │   ├── construct.rs       #       and-type construction / generic type construction
│   │   │   ├── generic.rs         #       explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       overload / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   module-level checks (after splitting checker.rs)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     annotation type-name validation + is_predicate_head (now a true submodule of checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     imports/exports / unused imports
│   │   └── semantic_tokens.rs     #     semantic token collection (now a true submodule of checker)
│   ├── refine/                    #   refined types (currently checker/refinement.rs, a 1,107-line file)
│   │   ├── mod.rs                 #     collect_refined_binding_checks
│   │   ├── binding.rs             #     revalidate_refined
│   │   ├── call_arg.rs            #     check_call_arg_refinements
│   │   ├── return_.rs             #     check_return_refinement
│   │   └── walk.rs                #     refined_walk_* + RefinedWalkCtx
│   └── layers/                    #   cross-cutting analyses
│       ├── README.md              #     must describe the actual layer order, not the intended layer order
│       ├── ownership.rs
│       ├── termination.rs
│       ├── predicate.rs
│       └── equivalence.rs
│
├── proof/                         # L3: proof and verification support (promoted from typecheck/proof/ to top level; the driver obligations ledger holds proof_calls, sema's three layers share an SMT backend, and cross-layer consumption requires promotion to top level)
│   ├── mod.rs                     #   ProofResult / ProofContext / ProofFunctionCall
│   ├── context.rs
│   ├── verdict.rs
│   ├── dep_graph.rs
│   └── smt/                       #   Solver trait + Z3 backend + gate
│       ├── backend.rs
│       ├── z3_backend.rs
│       └── translate.rs
│
├── middle/                        # L3 lower half: IR
│   ├── ir/                        #   SSA IR (see 04)
│   │   ├── mod.rs
│   │   ├── operand.rs             #     Operand (Temp/Label/Register dead variants removed)
│   │   ├── instr.rs               #     Instruction (including Phi)
│   │   ├── block.rs               #     BasicBlock
│   │   ├── fn_.rs                 #     FunctionIR / LocalSlot
│   │   └── verify.rs              #     verify_loose / verify_ssa
│   ├── lower/                     #   AST → IR (after splitting ir_gen.rs)
│   │   ├── mod.rs                 #     AstToIrGenerator
│   │   ├── scope.rs               #     scopes and register frames (RAII)
│   │   ├── module_ir.rs
│   │   ├── const_eval.rs
│   │   ├── globals.rs
│   │   ├── stmt.rs
│   │   ├── curry.rs
│   │   ├── loops.rs
│   │   ├── query.rs               #     pure query utilities
│   │   ├── expr/                  #     expression lowering
│   │   └── synth.rs               #     sole place allowed to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   passes over IR
│   │   ├── mono/                  #     monomorphization (remove 415 lines of residual closure code)
│   │   ├── dce/                   #     post-mono dead-code elimination (root-set mark-sweep)
│   │   └── ...
│   ├── codegen/                   #   IR → bytecode lowering
│   │   ├── mod.rs                 #     CodegenContext
│   │   ├── translator.rs
│   │   └── operand.rs             #     u8 stack slots (no real register file)
│   └── bytecode/                  #   bytecode domain: opcode vocabulary + containers + codec
│       ├── opcode.rs              #     sole opcode vocabulary (+ generation-time gate)
│       ├── file.rs                #     BytecodeFile serialization (MAGIC / VERSION)
│       ├── mod.rs                 #     BytecodeModule facade + Display
│       ├── instr.rs               #     BytecodeInstr
│       ├── instr_meta.rs          #     opcode() + size() (same file facilitates differential testing)
│       ├── decode/                #     decoding (split from the 1,400-line From implementation)
│       │   ├── mod.rs
│       │   ├── control.rs
│       │   ├── arith.rs
│       │   ├── call.rs
│       │   ├── concurrency.rs
│       │   ├── string.rs
│       │   ├── slot.rs
│       │   ├── aggregate.rs
│       │   ├── closure.rs
│       │   ├── rc.rs
│       │   └── field.rs
│       └── typeconv.rs
│
├── backends/                      # L4 execution
│   ├── common/
│   │   ├── heap.rs                #   L4 internal sharing: heap layout
│   │   └── value.rs               #   L4 internal sharing: runtime values
│   ├── interpreter/               #   interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #   opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #   split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + mixed .yx)
├── util/                          # Cross-layer utilities (diagnostics, span, cache, i18n; retain the existing name—the Go "avoid util" convention referenced by 08 is only moderately applicable, and renaming would create net churn without domain benefit, so it is recorded as an exception)
├── formatter/                     # Formatting
├── lsp/                           # Language server
├── repl/                          # REPL (if retained, see Section D of 06)
└── package/                       # Package management
```

### Responsibilities and Boundary Invariants for Each Directory

| Directory                                 | Responsibility                                                                     | Invariant                                                                                                                                                                                    |
| ----------------------------------------- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Decide which stages to run, how many times to run them, and how failures propagate | **Must not** be depended on in reverse by L2/L3/L4; the set of stages must be an exhaustively matchable enum                                                                                 |
| `frontend/lexer`, `frontend/parser`       | Lexing and parsing; construct `ast/` nodes                                         | **Must not** `use` any layer other than `ast` (`sema` / `middle` / `backends`). Predicate names, type names, and operator semantics must all be passed downward as data                      |
| `ast/`                                    | Sole AST and type representation (top-level shared data domain, peer to parser)    | **Must not** contain a second definition of the same concept; must not `use` other layers (pure data and pure functions only)                                                                |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                          | Perform discovery and registration only; **do not run analysis stages**; analysis is scheduled by `driver`                                                                                   |
| `sema/`                                   | Type checking and static analysis                                                  | **Must not** construct IR; must not know about opcodes                                                                                                                                       |
| `proof/`                                  | Proof result types and SMT backends                                                | The Solver trait is the sole backend abstraction point; **must not** panic with `.expect()`                                                                                                  |
| `middle/ir/`                              | IR definitions and invariants                                                      | The IR must satisfy SSA discipline; a green `verify_ssa` is a prerequisite for merging                                                                                                       |
| `middle/lower/`                           | AST → IR                                                                           | In L3/L4 production code, the **only** place allowed to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                             | Depend only on IR, not `sema`; do not define the opcode vocabulary                                                                                                                           |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + codec                       | **The opcode vocabulary has exactly one owner**; `backends/` only consumes it and never defines it; `sema` does not know about opcodes                                                       |
| `backends/`                               | Execution                                                                          | **Must not** reference L1/L2 in reverse; must not know about the AST                                                                                                                         |
| `middle/passes/mono/`                     | Passes over IR                                                                     | Must not reference `frontend`                                                                                                                                                                |
| `middle/passes/dce/`                      | Passes over IR (post-mono reachability removal)                                    | Must not reference `frontend`; the root-set and removal criteria have a single source in this module                                                                                         |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tool layer (outside the L1–L4 model)                                    | Consume only the `pub` APIs of L1–L4; must not touch `pub(crate)` (the leak count constrains them as well)                                                                                   |

### Current State → Target Mapping

| Current State                                                                                                                                                                   | Target                                                                                                                                                                                                                                                                                                      | Document |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------- |
| `frontend/pipeline.rs` (740 lines, hand-written five-stage if chain)                                                                                                            | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                           | 02       |
| `frontend/module/orchestrator.rs` (1,528 lines, four entry points, 60% branching)                                                                                               | Leave only discovery/registration in `frontend/module/`; move compilation logic to `driver`                                                                                                                                                                                                                 | 02       |
| `frontend/compiler.rs` (267 lines)                                                                                                                                              | Slim it down to a thin wrapper around `driver`                                                                                                                                                                                                                                                              | 02       |
| `frontend/core/lexer/literals.rs` (1,568 lines, four radix scanners + three escape decoders)                                                                                    | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                          | 05       |
| `frontend/core/parser/pratt/` (hand-written match dispatch, two BP ladders)                                                                                                     | `frontend/parser/grammar/` + one precedence table                                                                                                                                                                                                                                                           | 05       |
| `frontend/core/parser/ast.rs` (1,166 lines: `Expr`/`StmtKind`/`Type`/`Pattern` definitions)                                                                                     | Split into top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                               | 03 / D1  |
| `frontend/core/parser/statements/declarations.rs` (1,015 lines, 8–10 responsibilities)                                                                                          | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                           | 05       |
| `typecheck/checker.rs` (4,167 lines + three true submodules: `checker/annotations.rs` 470 lines, `checker/refinement.rs` 1,107 lines, `checker/semantic_tokens.rs` 1,553 lines) | `sema/check/` + `sema/refine/`; change `include!` to a real `mod` (completed in 5.1), move the refinement block into a submodule and consolidate its entry point (completed in 5.2: the entry point is `&self` and returns diagnostics), and move the annotation family into a submodule (completed in 5.3) | 02 / 05  |
| `typecheck/checker/semantic_tokens.rs` (1,553 lines, already a true submodule of `checker`)                                                                                     | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                             | 02       |
| `typecheck/inference/expressions.rs` (formerly a single file)                                                                                                                   | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; merging `statements.rs` and renaming `inference/` are separate cases)                                                                                                                   | 05 / 04  |
| `typecheck/inference/statements.rs` (2,887 lines)                                                                                                                               | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                                  | 05       |
| `typecheck/types/mono.rs` (1,077 lines, including a synonym table)                                                                                                              | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                             | 03       |
| `typecheck/types/const_data.rs` (second operator enum)                                                                                                                          | Align with the operators of `ast::Type`                                                                                                                                                                                                                                                                     | 03       |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                    | Delete                                                                                                                                                                                                                                                                                                      | 06       |
| `typecheck/layers/dispatch.rs` (entire chain unused)                                                                                                                            | Delete                                                                                                                                                                                                                                                                                                      | 06       |
| `typecheck/layers/`                                                                                                                                                             | `sema/layers/` + change `README.md` to the actual layer order                                                                                                                                                                                                                                               | 06       |
| `typecheck/proof/`                                                                                                                                                              | Promote to top-level `proof/`                                                                                                                                                                                                                                                                               | 02       |
| `middle/core/ir_gen.rs` (formerly a single file, no tests)                                                                                                                      | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                               | 04       |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                 | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                                  | 04       |
| `middle/core/bytecode.rs` (2,422 lines, 1,400-line `From`) + `middle/passes/codegen/bytecode.rs` (763 lines, serialization)                                                     | Merge into `middle/bytecode/`: `opcode.rs` vocabulary + `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                          | 06       |
| `backends/common/opcode.rs` (83-constant vocabulary)                                                                                                                            | `middle/bytecode/opcode.rs` (eliminate the L3→L4 reverse dependency)                                                                                                                                                                                                                                        | 06       |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                       | Delete `416-830`; retain 340 lines                                                                                                                                                                                                                                                                          | 06       |
| `std/fs.rs`, `std/net.rs`, etc. (native API bindings)                                                                                                                           | No relocation                                                                                                                                                                                                                                                                                               | —        |
| `repl/` (1,152 lines, no tests, no echo)                                                                                                                                        | Retain or delete; see Section D of 06                                                                                                                                                                                                                                                                       | 06       |

**Renaming directories is not the goal.** Changes fall into two categories:

- **Internal structures that must change:** the **internal structure** of the three files
  `middle/core/ir_gen.rs` (8,448 lines), `typecheck/checker.rs` (4,167 lines + true submodules of
  470 / 1,107 / 1,553 lines), and `typecheck/inference/expressions.rs` (5,525 lines).
- **Directory hierarchy: renaming.** Rename `typecheck/` → `sema/`, rename `middle/core/` →
  `middle/ir/`, split `parser/ast.rs` into top-level `ast/` (move the `Type` definition into
  `type_.rs`), and migrate the opcode vocabulary to `middle/bytecode/`, completing these together
  with P5/P6 (Decision D1). **Do not phase this work and do not make it “optional”.** The reason is
  that a directory name is the first signal of its responsibility—`middle/core/` currently contains
  three unrelated things: `ir.rs`, `ir_gen.rs`, and `bytecode.rs`, so the name is no longer
  meaningful. The AST is consumed by every layer, and placing it under `frontend/` would mislead
  downstream paths. CI checks enforce the boundaries, but **the check rules refer to the directory
  responsibility table, and that table must match the actual directory names**; otherwise,
  `check-boundary.py` cannot determine whether code is in the correct location.

### Naming Conventions

| Rule                                                                            | Rationale                                                                                                                                                         |
| ------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                         | Prevents parallel definitions such as “three type representations”                                                                                                |
| The submodule directory of `foo.rs` is called `foo/`                            | Consistent with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                               |
| Cross-layer references must go through `pub` APIs, not `pub(crate)` leaks       | The **count** of `pub(crate)` leaks serves as a boundary-erosion metric and may decrease but never increase (a semantic boundary metric, not a line-count metric) |
| Do not add `pub` to internal implementations unless they form a cross-layer API | Reduces the visibility surface                                                                                                                                    |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                   | Since Rust 2024, `type` and `fn` are reserved words                                                                                                               |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                        | See Section D of 06: parallel copies used to express “the new version” are a common source of dead code                                                           |

## Feature Routing Tables

These tables answer **“I want to add X; where should I change it?”** This is the most valuable
long-term part of this document set—it does not become obsolete after any single refactoring.

### Routing Table A: Language Features

| What to Add                          | L2 Lexing                                                                | L2 Parsing                                                                                                                                                 | L3 Semantics                                                                                                                                        | L3 IR                                           | L4 Execution                                        | Gate/Documentation                                                                                             |
| ------------------------------------ | ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                  | Add `TokenKind` to the keyword table in `lexer/state.rs` and `tokens.rs` | Add a BP constant to `pratt/precedence.rs`, an arm to `infix_info` in `led.rs`, a mapping to `parse_binary` in `led.rs`, and a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                        | Corresponding lowering in `lower/`              | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                  |
| **Unary operator**                   | Same as above                                                            | Add an arm to `prefix_info` in `nud.rs` + a new parse function + an `UnOp` variant to `ast.rs`                                                             | `infer_unary`                                                                                                                                       | Same as above                                   | Same as above                                       | RFC-010 table                                                                                                  |
| **Constant-evaluation operators** ⚠️ | —                                                                        | —                                                                                                                                                          | **`types/const_data.rs:234` `BinOp` / `:321` `UnOp` are a second parallel enum to `ast::BinOp`/`ast::UnOp`, with no `From`/`TryFrom` between them** | `ir_gen.rs:2317` requires `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                |
| **Expression form**                  | —                                                                        | Add an `Expr` variant to `ast.rs` + `nud.rs`/`led.rs`                                                                                                      | Add an infer method to `inference/expressions.rs`                                                                                                   | Add a module under `lower/exprs/`               | `opcode.rs` or reuse                                | —                                                                                                              |
| **Statement form**                   | —                                                                        | Add a `StmtKind` variant to `ast.rs` + `statements/`                                                                                                       | `inference/statements.rs`                                                                                                                           | `lower/`                                        | Same as above                                       | —                                                                                                              |
| **Type construction**                | —                                                                        | `Type` in `ast.rs` (see 03)                                                                                                                                | `types/mono.rs` + `solver.rs`                                                                                                                       | `FunctionCode.params` type                      | Serialization                                       | RFC-011                                                                                                        |
| **Pattern form**                     | —                                                                        | `parse_pattern` + `expr_to_pattern` in `pratt/`                                                                                                            | `inference/expressions/match.rs` (`check_pattern` family; the standalone inference engine was removed with #596)                                    | `compile_pattern` in `lower/`                   | `opcode.rs`                                         | RFC-010b                                                                                                       |
| **Diagnostic code**                  | —                                                                        | —                                                                                                                                                          | —                                                                                                                                                   | —                                               | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (automatically validated by the `build.rs` gate) |
| **Warning (W prefix)**               | —                                                                        | —                                                                                                                                                          | —                                                                                                                                                   | —                                               | —                                                   | Same as above; note that warnings are not included in the error count                                          |

> **Current pain point**: adding a binary operator requires changes in **6–7 places** (within the
> parser/lexer) and in **17 production files** downstream of `BinOp::`. Whether an omission is
> detected falls into three categories:
>
> - **The compiler catches it**: at locations that perform an **exhaustive `match`** on
>   `ast::BinOp`, an omission directly causes a compilation failure. This accounts for most
>   locations.
> - **The compiler cannot catch it (the real blind spots)**: the `matches!` macro, `_` fallback
>   arms, and **three categories of cross-enum cases**. The first two omissions manifest as “the new
>   operator is treated as a different operator”; the third (`ast::BinOp` ↔ `const_data::BinOp`) is
>   completely silent—the two types compile independently.
> - **L4 does not participate**: `backends/interpreter/` has **zero references** to `BinOp` or
>   `ast:`—the interpreter never sees the AST and recognizes only opcodes. Downstream pressure is
>   therefore concentrated in L3, not L4.
>
> Goal: after the grammar-driven migration, reduce this to 1–2 places + 1 automatically generated
> location (see 05); resolve the cross-enum portion through same-source generation (see 05); and
> consolidate the bytecode layer’s third operator enum (`BinaryOp`/`UnaryOp`/`CompareOp`) through
> the opcode generation-time gate (see 06 F8).

### Routing Table B: Compilation Mechanisms

| What to Add                                                   | Location                                                                                                                                                                             | Locations That Must Change in Sync                                                                                                                                                                                                                                                                               |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compilation stage**                                         | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                           | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces every addition to be completed), and CI stage-coverage tests                                                                                                                |
| **Cross-stage check layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                                    | Register it in the stage table + update `layers/README.md` (**the call-order table must correspond line by line to the call sites in `checker.rs`**) + emit the result into `Obligations`                                                                                                                        |
| **Opcode**                                                    | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; migrate it with the bytecode-domain consolidation and consolidate every touchpoint into one `middle/` directory) | **5 locations**: `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the `From<BytecodeFile>` decoding match, and `translate_*` in `translator.rs`. Only two are enforced by exhaustive compiler matches; the other three fail only when running a `.42` artifact. A generation-time gate is required (see 06) |
| **CLI subcommand**                                            | `Commands` enum in `main.rs`                                                                                                                                                         | The `pub` entry points in `lib.rs` (currently 7) and `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                          |
| **LSP capability**                                            | Add a handler under `lsp/handlers/`                                                                                                                                                  | `handle_request` in `lsp/server.rs` (currently 274 lines with 13 repetitions of the same boilerplate) and state in `lsp/world.rs`                                                                                                                                                                                |
| **Standard-library API**                                      | `src/std/*.rs`                                                                                                                                                                       | **Automatic gates already exist**: byte-for-byte comparison in `gen_interfaces.rs` + marked-range drift detection in `gen_docs.rs`. This is the most mature pattern in the project and should be extended to the opcode and type tables                                                                          |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions

| Reverse Dependency                                                | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Resolution                                                                                                                    | Owning Document |
| ----------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 occurrences, in the same function**) | **Eliminated**—the operator interface specification in 6.4.3 was changed to an injected probe (`parser/probe.rs`), so parser no longer `use`s typecheck (later renamed to sema in 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                                                   | Completed (6.4.3)                                                                                                             | 03              |
| Hard-coded predicate names in parser                              | **Eliminated**—the closed set was removed with `BuiltinProbe` in 6.6.9, and `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`), where it is answered only through an injected probe; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                                    | Completed (6.6.9)                                                                                                             | 03              |
| **Duplication created to avoid cross-module dependencies**        | **Eliminated**—6.4.4 consolidated the implementation into a single `name_used_as_type` (`src/ast/mod.rs`, migrated when AST was promoted to top level in 6.7.1a), and the declarations-side copy was deleted                                                                                                                                                                                                                                                                                                                                          | Completed (6.4.4)                                                                                                             | 03              |
| checker → internal layers functions                               | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` and consumed only within that layer; `checker/refinement.rs` has zero references to either (measured with grep on 2026-11-29)                                                                                                                                                                                                                                                                                                                      | Completed (promoted to the public API of `sema/layers/termination`)                                                           | 02              |
| Three parallel type representations                               | **Largely consolidated (6.2/6.3)**—bytecode and `Image::type_table` now use `MonoType`, the `From<MonoType> for IrType` bridge was removed, and dead variants of `ast::Type` were cleaned up. The remaining representations are `ast::Type` (the syntax-layer carrier) and `MonoType` (the semantic-layer carrier), with conversion at the single point `impl From<ast::Type> for MonoType` (`types/mono.rs`)                                                                                                                                         | Completed (6.2/6.3); the two remaining representations are the syntax/semantic layer carriers, with a single conversion point | 03              |
| Hand-written synonym table                                        | Eliminated—6.1.2 deleted 22 lowercase spelling aliases (S11.1 subsequently moved the DateTime compatibility alias; issue #513); `from_builtin_name` is now at `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                                                    | Completed (6.1.2 + S11.1)                                                                                                     | 03              |
| **Three parallel operator enums**                                 | **Cross-validation and gates are in place, and production aliases have been cleared**—8.3.1 established same-source cross-validation between the two `BinOp` enums (`pratt/tests/operator_sources.rs` serves as the proof gate); the bytecode side is compared against the generated opcode gate (S6.2); import aliases remain only in test files. **The three enum bodies still coexist**: `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (along with `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Complete unification awaits a design round (same-source generation or a single-source mapping form)                           | 03 / 05         |
| `include!`                                                        | Eliminated (5.1: `checker.rs` was changed to a real `mod semantic_tokens`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Complete                                                                                                                      | —               |

## Guidance for Future Extensions

### Checklist When Adding a Language Feature

1. **Consult Routing Table A first** to determine the correct location. Do not choose files by
   intuition.
2. **Types first**: if the feature involves types, follow the single representation in 03; do not
   add a third representation.
3. **Keep gates in sync**: diagnostic-code changes must simultaneously update `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table**—`build.rs` enforces consistency among all
   three.
4. **Register the stage**: if the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Check reverse dependencies**: new code must not make L2 depend on L3 or L4 depend on L1/L2.
6. **Wire up tests**: a new test directory must also have a `mod` declaration in its parent module;
   otherwise, it will not run. The newly added CI check will catch this.

### When Adding a “Layer” (Such as a Future Static Check)

1. Create a module under `sema/layers/`; it **must not depend on any higher-numbered layer**.
2. Put its outputs into `Obligations`, where the orchestration layer consumes them uniformly.
3. Update `sema/layers/README.md` so that it **describes the actual layer order** (take line numbers
   from the current tree and use function names or driver points as anchors).
4. Register it in the `Stage` enum and explicitly declare the modes in which it runs in
   `Program::stages()`.

---

## Where to Find the Maintenance Mechanism

The anti-regression gates (CI checklist, decision procedure, and three prohibitions) have moved to
[08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This document answers only “where things belong”: dependency direction standards, target directory
structure, feature routing tables, and naming conventions.

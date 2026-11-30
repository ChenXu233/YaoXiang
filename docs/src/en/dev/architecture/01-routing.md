# Feature Routing and Dependency Rules

> **Supplementary design document**. This is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). It
> defines the **module boundaries, dependency directions, target directory structure, feature
> routing table, and anti-regression mechanism** within the four-layer model.
>
> The four-layer model itself, glossary, execution stages, and acceptance criteria are covered in
> the main RFC-039 document. See the other documents in this directory for detailed layer designs.

## Dependency Direction Rules

The following rules are enforced by CI checks (see [Anti-Regression Mechanism](#防反弹机制)):

| Rule                                                         | Check Method                                                                                                                  | Current Status                                                                                                                                                                                                                                                 |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `include!` is forbidden                                      | `grep -rn 'include!' src/` should return 0                                                                                    | 0 occurrences (eliminated in 5.1: `checker.rs` converted to a real `mod`)                                                                                                                                                                                      |
| L2 must not `use` L3                                         | `check-boundary.py` B2: scans `src/frontend/core/{lexer,parser}/` and `src/ast/` for `use ...(sema\|types\|middle\|backends)` | **0 occurrences** (cleared after WBS 6.4.3 changed the operator specification to injected probes; the sole exemption = two `// reason:` instances in `pratt/tests/operator_sources.rs`—same-source cross-validation in 8.3.1 requires sema specification data) |
| L3/L4 must not `use` L2                                      | Scans `sema/`, `proof/`, `middle/`, and `backends/` for `use ...frontend::{lexer,parser,module}`                              | Currently 0; baseline is 0 (AST is a top-level domain and requires no exemption clause)                                                                                                                                                                        |
| L4 must not back-reference L1/L2                             | `check-boundary.py` B3: scans L3/L4 directories for `use ...frontend::core::{lexer,parser}`                                   | Baseline 0 (the `lexer::tokens` data path and test directories are exempt)                                                                                                                                                                                     |
| The opcode vocabulary has a single owner: `middle/bytecode/` | `check-boundary.py` B5: scans all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`    | Complete (D1 6.7.1b migration settled: 80 constants have a single owner; a definition in any other location is a violation)                                                                                                                                    |
| Cross-layer `pub(crate)` leaks may only decrease             | Counted and folded into the baseline file                                                                                     | Cross-layer leaks still exist; the current count is calculated and reported by `scripts/ci/check-boundary.py` (total and per-directory)                                                                                                                        |
| Hard-coded type/predicate names are forbidden                | `check-boundary.py` B6: scans `src/frontend/core/{parser}/` and `src/ast/` for built-in type-name string literals             | 0 occurrences (cleared in 6.6.9: the closed set was removed with `BuiltinProbe`; `CONST_PARAM_TYPES` was moved back to L3 and is answered through an injected probe)                                                                                           |

## Target Directory Structure (After Completion)

The following is the shape **after all implementation phases are complete**, not the target of the
first step. See the mapping table below for the difference between the current and target shapes.

```
src/
├── driver/                        # L1 orchestration: sole decision point
│   ├── mod.rs                     #   Driver, run()
│   ├── stage.rs                   #   Stage enum (exhaustive) + StageScope
│   ├── program.rs                 #   Program: SingleFile / MultiFile / Check / Lsp / Embedded / WasmPlayground
│   ├── obligations.rs             #   Obligations ledger + assert_drained()
│   ├── unit.rs                    #   Unit: single compilation unit (path + source + tokens + ast + type_result + ir)
│   └── diagnostics.rs             #   Cross-stage diagnostic aggregation + exit-code decision
│
├── frontend/                      # L2 lexing and parsing
│   ├── lexer/                     #   Declarative: numbers unified under scan_radix(base),
│   │   ├── mod.rs                 #     Sole escape-decoding implementation (merge the 3 copies in literals.rs)
│   │   ├── number.rs              #     Replaces 4 identical line-by-line radix scanners
│   │   ├── escape.rs              #     Sole escape decoder
│   │   ├── string.rs              #     Strings / multiline strings
│   │   ├── fstring.rs             #     f-string; interpolation advances into parser without nesting tokenize
│   │   └── token.rs               #     TokenKind (single source)
│   ├── parser/                    #   Grammar-driven: single precedence table, no raw magic numbers
│   │   ├── mod.rs                 #     parse_module
│   │   ├── grammar/               #     Grammar definitions (added after the grammar-driven migration)
│   │   ├── pattern.rs             #     parse_pattern + expr_to_pattern
│   │   └── error.rs               #     synchronize() + Error placeholder node
│   └── module/                    #   Multi-file: discovery / registry / roles
│       ├── mod.rs
│       ├── registry.rs            #     ModuleRegistry
│       ├── resolver.rs            #     Resolver
│       ├── roles.rs               #     Script / Bin / Lib / Test / Internal
│       ├── consistency.rs         #     lock / vendor consistency (merge ~60 lines of near-duplicate code)
│       └── discover.rs            #     Discovery strategy that follows use declarations
│
├── ast/                           # Sole AST + sole type carrier (top-level domain, peer to parser; see 03)
│   ├── mod.rs
│   ├── expr.rs                    #   Expr (after convergence; see 03 for handling dead variants)
│   ├── stmt.rs                    #   StmtKind (remove signature_params)
│   ├── type_.rs                   #   Sole type structure Type + NameKind (26 → reduced variant set after convergence)
│   └── pattern.rs
│
├── sema/                          # L3 upper half: types and static analysis (currently typecheck/)
│   ├── types/                     #   MonoType working representation + solving (see 03 for the two roles)
│   │   ├── mod.rs
│   │   ├── repr.rs                #     MonoType definition (working representation)
│   │   ├── universe.rs            #     UniverseLevel (currently in mono.rs)
│   │   ├── infer.rs               #     Inference entry point
│   │   ├── solver.rs              #     unify / substitute
│   │   └── eval/                  #     Constant evaluation (includes the sole const_data)
│   │       ├── mod.rs
│   │       ├── const_data.rs      #     Sole ConstExpr; sole source of operators (merge the existing 2 sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   Expression / statement inference
│   │   ├── mod.rs                 #     Location of StatementChecker
│   │   ├── call/                  #     Split infer_call_expr (see the split axes in 03/04)
│   │   │   ├── mod.rs             #       Dispatch by "callee form"
│   │   │   ├── construct.rs       #       Sum type construction / generic type construction
│   │   │   ├── generic.rs         #       Explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       Overload / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   Module-level checks (after splitting checker.rs)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     Annotation type-name validation + is_predicate_head (now a proper submodule of checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     Import/export / unused imports
│   │   └── semantic_tokens.rs     #     Semantic token collection (now a proper submodule of checker)
│   ├── refine/                    #   Refinement types (currently the 1107-line checker/refinement.rs)
│   │   ├── mod.rs                 #     collect_refined_binding_checks
│   │   ├── binding.rs             #     revalidate_refined
│   │   ├── call_arg.rs            #     check_call_arg_refinements
│   │   ├── return_.rs             #     check_return_refinement
│   │   └── walk.rs                #     refined_walk_* + RefinedWalkCtx
│   └── layers/                    #   Cross-cutting analyses
│       ├── README.md              #     Must be the actual layer order, not the intended layer order
│       ├── ownership.rs
│       ├── termination.rs
│       ├── predicate.rs
│       └── equivalence.rs
│
├── proof/                         # L3: proof and verification support (promoted from typecheck/proof/ to top level; the driver obligations ledger holds proof_calls; sema's three layers share an SMT backend, so it is promoted for cross-layer consumption)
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
│   │   ├── operand.rs             #     Operand (dead Temp/Label/Register variants removed)
│   │   ├── instr.rs               #     Instruction (including Phi)
│   │   ├── block.rs               #     BasicBlock
│   │   ├── fn_.rs                 #     FunctionIR / LocalSlot
│   │   └── verify.rs              #     verify_loose / verify_ssa
│   ├── lower/                     #   AST → IR (after splitting ir_gen.rs)
│   │   ├── mod.rs                 #     AstToIrGenerator
│   │   ├── scope.rs               #     Scopes and register frames (RAII)
│   │   ├── module_ir.rs
│   │   ├── const_eval.rs
│   │   ├── globals.rs
│   │   ├── stmt.rs
│   │   ├── curry.rs
│   │   ├── loops.rs
│   │   ├── query.rs               #     Pure query utilities
│   │   ├── expr/                  #     Expression lowering
│   │   └── synth.rs               #     Sole place allowed to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   Passes on IR
│   │   ├── mono/                  #     Monomorphization (remove 415 lines of leftover closure code)
│   │   ├── dce/                   #     Post-mono dead-code elimination (root-set mark-sweep)
│   │   └── ...
│   ├── codegen/                   #   IR → bytecode lowering
│   │   ├── mod.rs                 #     CodegenContext
│   │   ├── translator.rs
│   │   └── operand.rs             #     u8 stack slots (no real register file)
│   └── bytecode/                  #   Bytecode domain: opcode vocabulary + containers + encoding/decoding
│       ├── opcode.rs              #     Sole opcode vocabulary (+ generation-time gate)
│       ├── file.rs                #     BytecodeFile serialization (MAGIC / VERSION)
│       ├── mod.rs                 #     BytecodeModule facade + Display
│       ├── instr.rs               #     BytecodeInstr
│       ├── instr_meta.rs          #     opcode() + size() (same file facilitates differential testing)
│       ├── decode/                #     Decoding (split the existing 1400-line From implementation)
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
│   │   ├── heap.rs                #   Shared within L4: heap layout
│   │   └── value.rs               #   Shared within L4: runtime value
│   ├── interpreter/               #   Interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #   opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #   Split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + mixed .yx)
├── util/                          # Cross-layer utilities (diagnostics, span, cache, i18n; retain the existing name—the Go "avoid util" guidance referenced in 08 is only moderately applicable; renaming would cause net churn with no domain benefit, so it is recorded as an exception)
├── formatter/                     # Formatting
├── lsp/                           # Language service
├── repl/                          # REPL (if retained, see Section D of 06)
└── package/                       # Package management
```

### Responsibilities and Boundary Invariants for Each Directory

| Directory                                 | Responsibility                                                                    | Invariants                                                                                                                                                                                    |
| ----------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Determines which stages run, how many times they run, and how failures propagate  | **Must not** be reverse-depended on by L2/L3/L4; the stage set must be an exhaustively enumerable set                                                                                         |
| `frontend/lexer`, `frontend/parser`       | Lexing and parsing; constructs `ast/` nodes                                       | **Must not** `use` any layer other than `ast` (`sema` / `middle` / `backends`). Predicate names, type names, and operator semantics must all be passed down as data                           |
| `ast/`                                    | Sole AST and type representation (top-level shared data domain, peer to `parser`) | **Must not** contain a second definition of the same concept; does not `use` other layers (pure data and pure functions only)                                                                 |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                         | Performs discovery and registration only; **does not run analysis stages**; the driver schedules analysis                                                                                     |
| `sema/`                                   | Type checking and static analysis                                                 | **Must not** construct IR; is unaware of opcodes                                                                                                                                              |
| `proof/`                                  | Proof result types and SMT backend                                                | The Solver trait is the sole backend abstraction point; **must not** panic through `.expect()`                                                                                                |
| `middle/ir/`                              | IR definitions and invariants                                                     | The IR follows SSA discipline; a green `verify_ssa` is a prerequisite for merging                                                                                                             |
| `middle/lower/`                           | AST → IR                                                                          | The **only** place in L3/L4 production code permitted to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                            | Depends only on IR, not `sema`; does not define the opcode vocabulary                                                                                                                         |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + encoding/decoding          | **Sole owner of the opcode vocabulary**; `backends/` only consumes it and does not define it; `sema` is unaware of opcodes                                                                    |
| `backends/`                               | Execution                                                                         | **Must not** back-reference L1/L2; is unaware of the AST                                                                                                                                      |
| `middle/passes/mono/`                     | Pass on IR                                                                        | Must not reference `frontend`                                                                                                                                                                 |
| `middle/passes/dce/`                      | Pass on IR (post-mono reachability removal)                                       | Must not reference `frontend`; the root set and removal criterion live in a single place in this module                                                                                       |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tool layers (outside the L1-L4 model)                                  | Consume only the `pub` APIs of L1-L4; must not touch `pub(crate)` (the leak count also constrains these layers)                                                                               |

### Current State → Target Mapping

| Current State                                                                                                                                                                               | Target                                                                                                                                                                                                                                                                                                              | Doc     |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------- |
| `frontend/pipeline.rs` (740 lines, 5-stage handwritten `if` chain)                                                                                                                          | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                                   | 02      |
| `frontend/module/orchestrator.rs` (1528 lines, 4 entry points, 60% branching)                                                                                                               | `frontend/module/` retains only discovery/registration; compilation logic moves to `driver`                                                                                                                                                                                                                         | 02      |
| `frontend/compiler.rs` (267 lines)                                                                                                                                                          | Slimmed down to a thin wrapper around `driver`                                                                                                                                                                                                                                                                      | 02      |
| `frontend/core/lexer/literals.rs` (1568 lines, 4 radix scanners + 3 escape decoders)                                                                                                        | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                                  | 05      |
| `frontend/core/parser/pratt/` (hand-written `match` dispatch, 2 BP ladders)                                                                                                                 | `frontend/parser/grammar/` + a single precedence table                                                                                                                                                                                                                                                              | 05      |
| `frontend/core/parser/ast.rs` (1166 lines: `Expr`/`StmtKind`/`Type`/`Pattern` definitions)                                                                                                  | Split into the top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                                   | 03 / D1 |
| `frontend/core/parser/statements/declarations.rs` (1015 lines, 8-10 areas of responsibility)                                                                                                | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                                   | 05      |
| `typecheck/checker.rs` (4167 lines + three proper submodules: `checker/annotations.rs` at 470 lines, `checker/refinement.rs` at 1107 lines, and `checker/semantic_tokens.rs` at 1553 lines) | `sema/check/` + `sema/refine/`; `include!` converted to a real `mod` (completed in 5.1), refinement blocks moved into submodules and their entry points consolidated (completed in 5.2: the entry point takes `&self` and returns diagnostics), and the annotation family moved into a submodule (completed in 5.3) | 02 / 05 |
| `typecheck/checker/semantic_tokens.rs` (1553 lines, already a proper submodule of `checker`)                                                                                                | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                                     | 02      |
| `typecheck/inference/expressions.rs` (originally a single file)                                                                                                                             | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; merging `statements.rs` and renaming `inference/` are separate matters)                                                                                                                         | 05 / 04 |
| `typecheck/inference/statements.rs` (2887 lines)                                                                                                                                            | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                                          | 05      |
| `typecheck/types/mono.rs` (1077 lines, including a synonym table)                                                                                                                           | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                                     | 03      |
| `typecheck/types/const_data.rs` (second operator enum set)                                                                                                                                  | Unified with the operator set in `ast::Type`                                                                                                                                                                                                                                                                        | 03      |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                                | Delete                                                                                                                                                                                                                                                                                                              | 06      |
| `typecheck/layers/dispatch.rs` (entire chain has zero callers)                                                                                                                              | Delete                                                                                                                                                                                                                                                                                                              | 06      |
| `typecheck/layers/`                                                                                                                                                                         | `sema/layers/` + change `README.md` to the actual layer order                                                                                                                                                                                                                                                       | 06      |
| `typecheck/proof/`                                                                                                                                                                          | Promote to the top-level `proof/`                                                                                                                                                                                                                                                                                   | 02      |
| `middle/core/ir_gen.rs` (originally a single file with zero tests)                                                                                                                          | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                                       | 04      |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                             | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                                          | 04      |
| `middle/core/bytecode.rs` (2422 lines, including 1400 lines of `From`) + `middle/passes/codegen/bytecode.rs` (763 lines of serialization)                                                   | Merge into `middle/bytecode/`: `opcode.rs` vocabulary + `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                                  | 06      |
| `backends/common/opcode.rs` (83-constant vocabulary)                                                                                                                                        | `middle/bytecode/opcode.rs` (eliminate the L3→L4 reverse dependency)                                                                                                                                                                                                                                                | 06      |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                                   | Delete `416-830`; retain 340 lines                                                                                                                                                                                                                                                                                  | 06      |
| `std/fs.rs`, `std/net.rs`, and similar native API bindings                                                                                                                                  | Remain in place                                                                                                                                                                                                                                                                                                     | —       |
| `repl/` (1152 lines, zero tests, no input echo)                                                                                                                                             | Retain or delete; see Section D of 06                                                                                                                                                                                                                                                                               | 06      |

**Directory renaming is not the goal.** Changes fall into two categories:

- **Internal structures that must change:** the **internal structures** of the three files
  `middle/core/ir_gen.rs` (8448 lines), `typecheck/checker.rs` (4167 lines + proper submodules of
  470 / 1107 / 1553 lines), and `typecheck/inference/expressions.rs` (5525 lines).
- **Directory hierarchy: renaming.** `typecheck/` → `sema/`, `middle/core/` → `middle/ir/`, and
  split `parser/ast.rs` into the top-level `ast/` (place the `Type` definition in `type_.rs`);
  migrate the opcode vocabulary to `middle/bytecode/`, completing all of this together with P5/P6
  (Decision D1). **No phased rollout and no “optional” treatment.** The reason is that a directory
  name is the first signal of responsibility—`middle/core/` currently contains three unrelated
  things: `ir.rs`, `ir_gen.rs`, and `bytecode.rs`, so the name is no longer meaningful. The AST is
  consumed by every layer, so placing it under `frontend/` would mislead downstream paths. CI checks
  enforce the boundaries, but **the check rules refer to the directory responsibility table, and
  that table must match the actual directory names**; otherwise, `check-boundary.py` cannot
  determine whether code is in the correct location.

### Naming Conventions

| Rule                                                                               | Rationale                                                                                                                                                |
| ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                            | Prevents parallel definitions such as “3 type representations”                                                                                           |
| The submodule directory for `foo.rs` is named `foo/`                               | Consistent with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                      |
| Cross-layer references must use the `pub` API rather than leaking `pub(crate)`     | The **count** of `pub(crate)` leaks serves as a boundary-erosion metric and may only decrease; it is a semantic boundary metric, not a line-count metric |
| Internal implementations are not declared `pub` unless they form a cross-layer API | Reduces the visibility surface                                                                                                                           |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                      | From Rust 2024 onward, `type` / `fn` are reserved words                                                                                                  |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                           | See Section D of 06: parallel copies used to express a “new version” are a common source of dead code                                                    |

## Feature Routing Tables

These answer the question: **“I want to add X; where should I change it?”** This is the most
valuable long-term part of this document set—it does not become obsolete after any single
refactoring.

### Routing Table A: Language Features

| What to Add                         | L2 Lexing                                                         | L2 Parsing                                                                                                                                                   | L3 Semantics                                                                                                                                           | L3 IR                                           | L4 Execution                                        | Gate/Documentation                                                                                             |
| ----------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                 | Keyword table in `lexer/state.rs`; add `TokenKind` to `tokens.rs` | Add a BP constant to `pratt/precedence.rs`, an arm to `led.rs`'s `infix_info`, and a mapping to `led.rs`'s `parse_binary`; add a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                           | Corresponding lowering in `lower/`              | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                  |
| **Unary operator**                  | Same as above                                                     | Add an arm to `nud.rs`'s `prefix_info` + a new parse function + a `UnOp` variant to `ast.rs`                                                                 | `infer_unary`                                                                                                                                          | Same as above                                   | Same as above                                       | RFC-010 table                                                                                                  |
| **Constant-evaluation operator** ⚠️ | —                                                                 | —                                                                                                                                                            | **`types/const_data.rs:234` `BinOp` / `:321` `UnOp` are a second set of enums parallel to `ast::BinOp`/`ast::UnOp`; neither has any `From`/`TryFrom`** | `ir_gen.rs:2317` requires `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                |
| **Expression form**                 | —                                                                 | Add an `Expr` variant to `ast.rs` + update `nud.rs`/`led.rs`                                                                                                 | Add an infer method to `inference/expressions.rs`                                                                                                      | Add a module under `lower/exprs/`               | `opcode.rs` or reuse                                | —                                                                                                              |
| **Statement form**                  | —                                                                 | Add a `StmtKind` variant to `ast.rs` + update `statements/`                                                                                                  | `inference/statements.rs`                                                                                                                              | `lower/`                                        | Same as above                                       | —                                                                                                              |
| **Type construction**               | —                                                                 | `ast.rs`'s `Type` (see 03)                                                                                                                                   | `types/mono.rs` + `solver.rs`                                                                                                                          | `FunctionCode.params` type                      | Serialization                                       | RFC-011                                                                                                        |
| **Pattern form**                    | —                                                                 | `pratt/`'s `parse_pattern` + `expr_to_pattern`                                                                                                               | `inference/patterns.rs`                                                                                                                                | `lower/`'s `compile_pattern`                    | `opcode.rs`                                         | RFC-010b                                                                                                       |
| **Diagnostic code**                 | —                                                                 | —                                                                                                                                                            | —                                                                                                                                                      | —                                               | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (automatically validated by the `build.rs` gate) |
| **Warning (W prefix)**              | —                                                                 | —                                                                                                                                                            | —                                                                                                                                                      | —                                               | —                                                   | Same as above; note that warnings do not count toward the error total                                          |

> **Current pain point**: adding a binary operator requires changes in **6-7 places** (within
> parser/lexer) + changes to the downstream `BinOp::` in **17 production files**. Omissions are
> detected at three levels:
>
> - **Caught by the compiler**: locations that perform an **exhaustive `match`** on `ast::BinOp`
>   fail to compile when an arm is missing. These account for the majority.
> - **Not caught by the compiler (the true blind spots)**: the `matches!` macro, `_` catch-all arms,
>   and the three **cross-enum** categories. The first two kinds of omissions manifest as the “new
>   operator being treated as a different operator.” The third kind (`ast::BinOp` ↔
>   `const_data::BinOp`) is completely silent—the two types compile independently.
> - **L4 is not involved**: `backends/interpreter/` has **zero references** to `BinOp` or
>   `ast::`—the interpreter never sees the AST and recognizes only opcodes. Downstream pressure
>   therefore centers on L3 rather than L4.
>
> Goal: after the grammar-driven migration, reduce this to 1-2 places + 1 autogenerated location
> (see 05); address the cross-enum portion through same-source generation (see 05), and consolidate
> the third operator enum set in the bytecode layer (`BinaryOp`/`UnaryOp`/`CompareOp`) through a
> generation-time gate (see 06 F8).

### Routing Table B: Compiler Mechanics

| What to Add                                                      | Landing Point                                                                                                                                                                 | Locations Requiring Synchronized Changes                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Compilation stage**                                            | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                    | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces completion), and CI stage-coverage tests                                                                                                                                                  |
| **Cross-stage checking layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                             | Register it in the stage table + update `layers/README.md` (**the call-order table must correspond line by line with the call sites in `checker.rs`**) + merge its outputs into `Obligations`                                                                                                                                  |
| **Opcode**                                                       | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; migrates with the bytecode-domain merge, consolidating all touchpoints into a single `middle/` directory) | **5 locations**: `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the `From<BytecodeFile>` decoding match, and the `translate_*` functions in `translator.rs`. Only 2 are enforced by exhaustive matches in the compiler; the other 3 fail only when a `.42` artifact is run. A generation-time gate is required (see 06) |
| **CLI subcommand**                                               | `Commands` enum in `main.rs`                                                                                                                                                  | `pub` entry points in `lib.rs` (currently 7), `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                                               |
| **LSP capability**                                               | Add a handler under `lsp/handlers/`                                                                                                                                           | `handle_request` in `lsp/server.rs` (currently 274 lines with 13 instances of repeated boilerplate), state in `lsp/world.rs`                                                                                                                                                                                                   |
| **Standard-library API**                                         | `src/std/*.rs`                                                                                                                                                                | **Automated gates already exist**: byte-for-byte comparison in `gen_interfaces.rs` + marked-region drift detection in `gen_docs.rs`. This is the most mature pattern in the project and should be extended to the opcode and type tables                                                                                       |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions That Must Be Eliminated

| Reverse Dependency                                              | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Elimination Method                                                                                                          | Owning Document |
| --------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 locations, in the same function**) | **Eliminated**—in 6.4.3, the operator-interface specification was changed to an injected probe (`parser/probe.rs`), so the parser no longer `use`s typecheck (later renamed to sema in 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                                               | Complete (6.4.3)                                                                                                            | 03              |
| Hard-coded predicate names in the parser                        | **Eliminated**—in 6.6.9, the closed set was removed with `BuiltinProbe`; `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`) and is answered only through the injected probe; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                                             | Complete (6.6.9)                                                                                                            | 03              |
| **Duplication created to avoid cross-module dependencies**      | **Eliminated**—in 6.4.4, these were merged into the single implementation `name_used_as_type` (`src/ast/mod.rs`, moved when AST was promoted to the top level in 6.7.1a), and the declaration-side copy was deleted                                                                                                                                                                                                                                                                                                                                    | Complete (6.4.4)                                                                                                            | 03              |
| checker → internal functions in layers                          | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` and consumed only within that layer; `checker/refinement.rs` has zero references to either (measured with grep on 2026-11-29)                                                                                                                                                                                                                                                                                                                       | Complete (moved to the public API of `sema/layers/termination`)                                                             | 02              |
| 3 parallel type representations                                 | **Largely converged (6.2/6.3)**—bytecode and `Image::type_table` were changed to use `MonoType`, the `From<MonoType> for IrType` bridge was deleted, and dead `ast::Type` variants were removed. The remaining representations are `ast::Type` (syntax-layer carrier) and `MonoType` (semantic-layer carrier), converted through the single point `impl From<ast::Type> for MonoType` (`types/mono.rs`)                                                                                                                                                | Complete (6.2/6.3); the remaining two representations are syntax/semantic layered carriers, with the conversion centralized | 03              |
| Hand-written synonym table                                      | Eliminated—in 6.1.2, 22 lowercase spelling aliases were deleted (S11.1 later moved out the DateTime compatibility alias, issue #513); `from_builtin_name` is now at `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                                               | Complete (6.1.2 + S11.1)                                                                                                    | 03              |
| **3 parallel operator enums**                                   | **Cross-validation and gates are in place, and production aliases have been cleared**—8.3.1 established same-source cross-validation for the two `BinOp` enums (`pratt/tests/operator_sources.rs` serves as a proof gate); the bytecode side is compared through an opcode generation-time gate (S6.2); only test files retain import aliases. **The three enum definitions still coexist**: `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (along with `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Full unification awaits a design round (same-source generation or a single mapping-table source)                            | 03 / 05         |
| `include!`                                                      | Eliminated in 5.1: `checker.rs` was converted to a real `mod semantic_tokens`                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Complete                                                                                                                    | —               |

## Guidance for Future Extensions

### Checklist When Adding a Language Feature

1. **Consult Routing Table A first** to determine the landing point. Do not rely on intuition to
   find files.
2. **Types first**: if the feature involves types, follow the single representation from 03; do not
   add a third representation.
3. **Synchronize the gates**: diagnostic-code changes must simultaneously update `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table**—`build.rs` enforces that all three agree.
4. **Register the stage**: if the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Check reverse dependencies**: new code must not cause L2 to depend on L3 or L4 to depend on
   L1/L2.
6. **Wire up tests**: a new test directory must also have a `mod` declaration in its parent module;
   otherwise, it will not run. A newly added CI check will catch this.

### Adding a “Layer” (Such as a Future Static Check)

1. Create a module under `sema/layers/` that **does not depend on any layer with a higher number**.
2. Record its outputs in `Obligations`, where the orchestration layer consumes them uniformly.
3. Update `sema/layers/README.md`—**make it describe the actual layer order** (take line numbers
   from the current tree and anchor locations by function name/driver point).
4. Register it in the `Stage` enum and explicitly declare in `Program::stages()` which modes run it.

---

## Where to Find the Maintenance Mechanism

The anti-regression gates (CI checklist, decision procedure, and three prohibitions) have moved to
[08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This document answers only “where things belong”: dependency-direction rules, target directory
structure, feature routing tables, and naming conventions.

# Feature Routing and Dependency Specification

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) and defines the
> **module boundaries, dependency directions, target directory structure, feature-routing table, and
> anti-regression mechanisms within the four-layer model**.
>
> The four-layer model itself, glossary, execution stages, and acceptance criteria are covered in
> the main RFC-039 text. See the remaining documents in this directory for detailed layer design.

## Dependency Direction Specification

The following rules are enforced by CI (see
[Anti-Regression Mechanism](08-maintenance-mechanism.md)):

| Rule                                                               | Enforcement Method                                                                                                           | Current Status                                                                                                                                                                                                                                               |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `include!` is prohibited                                           | `grep -rn 'include!' src/` should return 0                                                                                   | 0 occurrences (eliminated in 5.1: `checker.rs` was changed to a real `mod`)                                                                                                                                                                                  |
| L2 must not `use` L3                                               | `check-boundary.py` B2: scan `src/frontend/core/{lexer,parser}/` and `src/ast/` for `use ...(sema\|types\|middle\|backends)` | **0 occurrences** (cleared after WBS 6.4.3 changed the operator specification to an injected probe; sole exemption = two `// reason:` comments in `pratt/tests/operator_sources.rs`—the 8.3.1 same-source cross-validation requires sema specification data) |
| L3/L4 must not `use` L2                                            | Scan `sema/`, `proof/`, `middle/`, and `backends/` for `use ...frontend::{lexer,parser,module}`                              | The current count is 0, with a baseline of 0 (AST is a top-level domain and requires no waiver clause)                                                                                                                                                       |
| L4 must not reverse-reference L1/L2                                | `check-boundary.py` B3: scan L3/L4 directories for `use ...frontend::core::{lexer,parser}`                                   | Baseline 0 (the `lexer::tokens` data path and test directories are exempt)                                                                                                                                                                                   |
| The opcode vocabulary has a single owner: `middle/bytecode/`       | `check-boundary.py` B5: scan all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`    | Completed (the D1 6.7.1b migration is finalized: 79 constants have a single owner, and a definition anywhere else is a violation)                                                                                                                            |
| Cross-layer `pub(crate)` leakage may only decrease, never increase | The count is incorporated into baseline files                                                                                | Cross-layer leakage still exists; the current count is calculated and reported by `scripts/ci/check-boundary.py` (total + per directory)                                                                                                                     |
| Hard-coded type/predicate names are prohibited                     | `check-boundary.py` B6: scan `src/frontend/core/{parser}/` and `src/ast/` for built-in type-name string literals             | 0 occurrences (cleared in 6.6.9: the closed set was removed with the deletion of `BuiltinProbe`, and `CONST_PARAM_TYPES` was moved back to L3, where it is answered through injected probes)                                                                 |

## Target Directory Structure (After Implementation Is Complete)

The following is the shape **after all implementation phases are complete**, not the target for the
first step. See the mapping table below for the differences between the current and target
structures.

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
│   │   ├── mod.rs                 #     Sole escape-decoding implementation (consolidates the 3 copies in literals.rs)
│   │   ├── number.rs              #     Replaces 4 identical line-by-line radix scanners
│   │   ├── escape.rs              #     Sole escape decoder
│   │   ├── string.rs              #     Strings / multiline strings
│   │   ├── fstring.rs             #     f-string; interpolation now advances into the parser, with no nested tokenization
│   │   └── token.rs               #     TokenKind (single source)
│   ├── parser/                    #   Grammar-driven: one precedence table, no bare magic numbers
│   │   ├── mod.rs                 #     parse_module
│   │   ├── grammar/               #     Grammar definitions (added after the grammar-driven migration)
│   │   ├── pattern.rs             #     parse_pattern + expr_to_pattern
│   │   └── error.rs               #     synchronize() + Error placeholder node
│   └── module/                    #   Multi-file: discovery / registry / roles
│       ├── mod.rs
│       ├── registry.rs            #     ModuleRegistry
│       ├── resolver.rs            #     Resolver
│       ├── roles.rs               #     Script / Bin / Lib / Test / Internal
│       ├── consistency.rs         #     lock / vendor consistency (merges the current 60 near-duplicate lines)
│       └── discover.rs            #     Discovery strategy that follows use
│
├── ast/                           # Sole AST + sole type carrier (top-level domain, peer to parser; see 03)
│   ├── mod.rs
│   ├── expr.rs                    #   Expr (after convergence; see 03 for handling of dead variants)
│   ├── stmt.rs                    #   StmtKind (remove signature_params)
│   ├── type_.rs                   #   Sole type structure Type + NameKind (26 → converged variant set)
│   └── pattern.rs
│
├── sema/                          # L3 upper half: types and static analysis (currently typecheck/)
│   ├── types/                     #   MonoType working representation + solving (see 03 for the two roles)
│   │   ├── mod.rs
│   │   ├── repr.rs                #     MonoType definition (working representation)
│   │   ├── universe.rs            #     UniverseLevel (currently inside mono.rs)
│   │   ├── infer.rs               #     Inference entry point
│   │   ├── solver.rs              #     unify / substitute
│   │   └── eval/                  #     Constant evaluation (includes the sole const_data)
│   │       ├── mod.rs
│   │       ├── const_data.rs      #     Sole ConstExpr; sole source of operators (merges the current 2 sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   Expression / statement inference
│   │   ├── mod.rs                 #     Location of StatementChecker
│   │   ├── call/                  #     Split infer_call_expr (see the split axes in 03/04)
│   │   │   ├── mod.rs             #       Dispatch by "callee shape"
│   │   │   ├── construct.rs       #       Sum-type construction / generic type construction
│   │   │   ├── generic.rs         #       Explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       Overload / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (the sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   Module-level checks (after splitting checker.rs)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     Annotation type-name validation + is_predicate_head (currently an actual submodule of checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     Imports/exports / unused imports
│   │   └── semantic_tokens.rs     #     Semantic token collection (currently an actual submodule of checker)
│   ├── refine/                    #   Refinement types (currently the single-file checker/refinement.rs, 1,107 lines)
│   │   ├── mod.rs                 #     collect_refined_binding_checks
│   │   ├── binding.rs             #     revalidate_refined
│   │   ├── call_arg.rs            #     check_call_arg_refinements
│   │   ├── return_.rs             #     check_return_refinement
│   │   └── walk.rs                #     refined_walk_* + RefinedWalkCtx
│   └── layers/                    #   Cross-cutting analyses
│       ├── README.md              #     Must describe the actual layer order, not the intended layer order
│       ├── ownership.rs
│       ├── termination.rs
│       ├── predicate.rs
│       └── equivalence.rs
│
├── proof/                         # L3: proof and verification support (promoted from typecheck/proof/ to a top-level directory; the driver's obligation ledger holds proof_calls; sema's three layers share an SMT backend, so it is promoted because it is consumed across layers)
│   ├── mod.rs                     #   ProofResult / ProofContext / ProofFunctionCall
│   ├── context.rs
│   ├── verdict.rs
│   ├── dep_graph.rs
│   └── smt/                       #   Solver trait + Z3 backend + gates
│       ├── backend.rs
│       ├── z3_backend.rs
│       └── translate.rs
│
├── middle/                        # L3 lower half: IR
│   ├── ir/                        #   SSA IR (see 04)
│   │   ├── mod.rs
│   │   ├── operand.rs             #     Operand (dead Temp/Label/Register variants removed)
│   │   ├── instr.rs               #     Instruction (includes Phi)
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
│   │   └── synth.rs               #     Sole permitted place to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   Passes over IR
│   │   ├── mono/                  #     Monomorphization (delete 415 lines of closure remnants)
│   │   ├── dce/                   #     Post-mono dead-code elimination (root-set mark-sweep)
│   │   └── ...
│   ├── codegen/                   #   IR → bytecode lowering
│   │   ├── mod.rs                 #     CodegenContext
│   │   ├── translator.rs
│   │   └── operand.rs             #     u8 stack slots (no real register file)
│   └── bytecode/                  #   Bytecode domain: opcode vocabulary + containers + codec
│       ├── opcode.rs              #     Sole opcode vocabulary (+ generation-time gate)
│       ├── file.rs                #     BytecodeFile serialization (MAGIC / VERSION)
│       ├── mod.rs                 #     BytecodeModule facade + Display
│       ├── instr.rs               #     BytecodeInstr
│       ├── instr_meta.rs          #     opcode() + size() (same file to facilitate differential testing)
│       ├── decode/                #     Decoding (split from the current 1,400-line From)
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
│   │   └── value.rs               #   L4 internal sharing: runtime value
│   ├── interpreter/               #   Interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #   opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #   Split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + .yx hybrid)
├── util/                          # Cross-layer utilities (diagnostics, span, cache, i18n; retain existing names—the Go "avoid util" guidance referenced in 08 applies only moderately; renaming would add churn without domain benefit, so it is recorded as an exception)
├── formatter/                     # Formatting
├── lsp/                           # Language services
├── repl/                          # REPL (if retained, see Section D of 06)
└── package/                       # Package management
```

### Responsibilities and Boundary Invariants for Each Directory

| Directory                                 | Responsibility                                                                         | Invariants                                                                                                                                                                                    |
| ----------------------------------------- | -------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Determines which stages to run, how many times to run them, and how failures propagate | **Must not** be reverse-depended on by L2/L3/L4; the stage set must be an exhaustively matchable enum                                                                                         |
| `frontend/lexer`, `frontend/parser`       | Lexing and parsing; constructs `ast/` nodes                                            | **Must not** `use` any layer other than `ast` (`sema`/`middle`/`backends`). Predicate names, type names, and operator semantics must all be passed down as data                               |
| `ast/`                                    | The sole AST and type representation (top-level shared data domain, peer to `parser`)  | **Must not** contain a second definition of the same concept; must not `use` other layers (pure data and pure functions only)                                                                 |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                              | Performs discovery and registration only; **does not run analysis stages**; the `driver` orchestrates analysis                                                                                |
| `sema/`                                   | Type checking and static analysis                                                      | **Must not** construct IR; is unaware of opcodes                                                                                                                                              |
| `proof/`                                  | Proof result types and SMT backend                                                     | The `Solver` trait is the sole backend abstraction point; **must not** panic with `.expect()`                                                                                                 |
| `middle/ir/`                              | IR definitions and invariants                                                          | The IR satisfies SSA discipline; a green `verify_ssa` is a prerequisite for merging                                                                                                           |
| `middle/lower/`                           | AST → IR                                                                               | The **only** place in L3/L4 production code permitted to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                                 | Depends only on IR, not `sema`; does not define the opcode vocabulary                                                                                                                         |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + codec                           | **The opcode vocabulary has a single owner**; `backends/` only consumes it and never defines it; `sema` is unaware of opcodes                                                                 |
| `backends/`                               | Execution                                                                              | **Must not** reverse-reference L1/L2; is unaware of AST                                                                                                                                       |
| `middle/passes/mono/`                     | Passes over IR                                                                         | Must not reference `frontend`                                                                                                                                                                 |
| `middle/passes/dce/`                      | Passes over IR (post-mono reachability deletion)                                       | Must not reference `frontend`; the root-set/removal criteria live in one place in this module                                                                                                 |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tool layers (outside the L1–L4 model)                                       | Only consume the `pub` APIs of L1–L4; must not touch `pub(crate)` (the leakage count constrains them as well)                                                                                 |

### Current → Target Mapping

| Current                                                                                                                                                                                        | Target                                                                                                                                                                                                                                                                                                                 | Owning Document |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| `frontend/pipeline.rs` (740 lines, a hand-written if-chain across 5 stages)                                                                                                                    | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                                      | 02              |
| `frontend/module/orchestrator.rs` (1,528 lines, 4 entry points, 60% divergent)                                                                                                                 | `frontend/module/` retains only discovery/registration; compilation logic moves to `driver`                                                                                                                                                                                                                            | 02              |
| `frontend/compiler.rs` (267 lines)                                                                                                                                                             | Slimmed down to a thin wrapper around `driver`                                                                                                                                                                                                                                                                         | 02              |
| `frontend/core/lexer/literals.rs` (1,568 lines, 4 radix scanners + 3 escape decoders)                                                                                                          | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                                     | 05              |
| `frontend/core/parser/pratt/` (hand-written match dispatch, two BP ladders)                                                                                                                    | `frontend/parser/grammar/` + one precedence table                                                                                                                                                                                                                                                                      | 05              |
| `frontend/core/parser/ast.rs` (1,166 lines: definitions of `Expr`/`StmtKind`/`Type`/`Pattern`)                                                                                                 | Split into the top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                                      | 03 / D1         |
| `frontend/core/parser/statements/declarations.rs` (1,015 lines, 8–10 responsibility sections)                                                                                                  | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                                      | 05              |
| `typecheck/checker.rs` (4,167 lines + three actual submodules: `checker/annotations.rs` at 470 lines, `checker/refinement.rs` at 1,107 lines, and `checker/semantic_tokens.rs` at 1,553 lines) | `sema/check/` + `sema/refine/`; `include!` changed to a real `mod` (completed in 5.1), the refinement block moved into a submodule and its entry point consolidated (completed in 5.2: the entry point now takes `&self` and returns diagnostics), and the annotation family moved into a submodule (completed in 5.3) | 02 / 05         |
| `typecheck/checker/semantic_tokens.rs` (1,553 lines, already an actual submodule of `checker`)                                                                                                 | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                                        | 02              |
| `typecheck/inference/expressions.rs` (originally a single file)                                                                                                                                | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; merging `statements.rs` and renaming `inference/` will be handled separately)                                                                                                                      | 05 / 04         |
| `typecheck/inference/statements.rs` (2,887 lines)                                                                                                                                              | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                                             | 05              |
| `typecheck/types/mono.rs` (1,077 lines, includes a synonym table)                                                                                                                              | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                                        | 03              |
| `typecheck/types/const_data.rs` (a second operator enum)                                                                                                                                       | Align its operators with `ast::Type`                                                                                                                                                                                                                                                                                   | 03              |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                                   | Delete                                                                                                                                                                                                                                                                                                                 | 06              |
| `typecheck/layers/dispatch.rs` (entire chain has no callers)                                                                                                                                   | Delete                                                                                                                                                                                                                                                                                                                 | 06              |
| `typecheck/layers/`                                                                                                                                                                            | `sema/layers/` + `README.md` changed to describe the actual layer order                                                                                                                                                                                                                                                | 06              |
| `typecheck/proof/`                                                                                                                                                                             | Promote to a top-level `proof/`                                                                                                                                                                                                                                                                                        | 02              |
| `middle/core/ir_gen.rs` (originally a single file, zero tests)                                                                                                                                 | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                                          | 04              |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                                | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                                             | 04              |
| `middle/core/bytecode.rs` (2,422 lines, including a 1,400-line `From`) + `middle/passes/codegen/bytecode.rs` (763 lines, serialization)                                                        | Merge into `middle/bytecode/`: the `opcode.rs` vocabulary + the `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                             | 06              |
| `backends/common/opcode.rs` (83-constant vocabulary)                                                                                                                                           | `middle/bytecode/opcode.rs` (eliminating the L3→L4 reverse dependency)                                                                                                                                                                                                                                                 | 06              |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                                      | Delete `416-830`, retaining 340 lines                                                                                                                                                                                                                                                                                  | 06              |
| `std/fs.rs`, `std/net.rs`, and similar native API bindings                                                                                                                                     | Locations unchanged                                                                                                                                                                                                                                                                                                    | —               |
| `repl/` (1,152 lines, zero tests, no echo)                                                                                                                                                     | Retain or delete; see Section D of 06                                                                                                                                                                                                                                                                                  | 06              |

**Directory renaming is not the goal.** There are two categories of change:

- **Internal structures that must change**: the internal structures of these three files:
  `middle/core/ir_gen.rs` (8,448 lines), `typecheck/checker.rs` (4,167 lines + actual submodules of
  470 / 1,107 / 1,553 lines), and `typecheck/inference/expressions.rs` (5,525 lines).
- **Directory hierarchy: renaming.** `typecheck/` → `sema/`, `middle/core/` → `middle/ir/`,
  `parser/ast.rs` split into the top-level `ast/` (with the `Type` definition moved into
  `type_.rs`), and the opcode vocabulary migrated to `middle/bytecode/`, all completed together with
  P5/P6 (Decision D1). **No phasing and no “optional” treatment.** The rationale is that a directory
  name is the first signal of responsibility: `middle/core/` currently contains three unrelated
  things—`ir.rs`, `ir_gen.rs`, and `bytecode.rs`—so its name no longer reflects its contents; AST is
  consumed by every layer, and placing it under `frontend/` would mislead downstream paths. CI
  checks enforce the boundaries, but **the checks refer to the directory responsibility table, which
  must match the actual directory names**; otherwise, `check-boundary.py` cannot determine whether
  code is in the correct location.

### Naming Conventions

| Rule                                                                             | Rationale                                                                                                                                                |
| -------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                          | Prevents parallel definitions such as “three type representations”                                                                                       |
| The submodule directory for `foo.rs` is named `foo/`                             | Aligns with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                          |
| Cross-layer references must use `pub` APIs, not `pub(crate)` leaks               | The **count** of `pub(crate)` leaks serves as a boundary-erosion metric and may only decrease; it is a semantic boundary metric, not a line-count metric |
| Internal implementations must not be made `pub` unless they are cross-layer APIs | Reduces the visibility surface                                                                                                                           |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                    | Since Rust 2024, `type` / `fn` are reserved words                                                                                                        |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                         | See Section D of 06: expressing a “new version” through parallel copies is a common source of dead code                                                  |

## Feature Routing Table

**Answers “I want to add X; where should I change it?”** This is the most enduringly valuable part
of this document set—it does not become obsolete with any single refactoring.

### Routing Table A: Language Features

| What to Add                         | L2 Lexing                                                                | L2 Parsing                                                                                                                                                 | L3 Semantics                                                                                                                                                                | L3 IR                                        | L4 Execution                                        | Gates/Documentation                                                                                               |
| ----------------------------------- | ------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- | --------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                 | Add `TokenKind` to the keyword table in `lexer/state.rs` and `tokens.rs` | Add a BP constant to `pratt/precedence.rs`, an arm to `infix_info` in `led.rs`, a mapping to `parse_binary` in `led.rs`, and a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                                                | Corresponding lowering in `lower/`           | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                     |
| **Unary operator**                  | Same as above                                                            | Add an arm to `prefix_info` in `nud.rs` + a new parse function + a `UnOp` variant to `ast.rs`                                                              | `infer_unary`                                                                                                                                                               | Same as above                                | Same as above                                       | RFC-010 table                                                                                                     |
| **Constant-evaluation operator** ⚠️ | —                                                                        | —                                                                                                                                                          | **`types/const_data.rs:234` `BinOp` / `:321` `UnOp` are a second pair of enums parallel to `ast::BinOp`/`ast::UnOp`, with no `From`/`TryFrom` implementation between them** | `ir_gen.rs:2317` needs `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                   |
| **Expression form**                 | —                                                                        | Add an `Expr` variant to `ast.rs` + update `nud.rs`/`led.rs`                                                                                               | Add an inference method to `inference/expressions.rs`                                                                                                                       | Add a module under `lower/exprs/`            | `opcode.rs` or reuse                                | —                                                                                                                 |
| **Statement form**                  | —                                                                        | Add a `StmtKind` variant to `ast.rs` + update `statements/`                                                                                                | `inference/statements.rs`                                                                                                                                                   | `lower/`                                     | Same as above                                       | —                                                                                                                 |
| **Type construction**               | —                                                                        | `Type` in `ast.rs` (see 03)                                                                                                                                | `types/mono.rs` + `solver.rs`                                                                                                                                               | Type of `FunctionCode.params`                | Serialization                                       | RFC-011                                                                                                           |
| **Pattern form**                    | —                                                                        | `parse_pattern` + `expr_to_pattern` in `pratt/`                                                                                                            | `inference/expressions/match.rs` (the `check_pattern` family; the standalone inferencer was removed with #596)                                                              | `compile_pattern` in `lower/`                | `opcode.rs`                                         | RFC-010b                                                                                                          |
| **Diagnostic code**                 | —                                                                        | —                                                                                                                                                          | —                                                                                                                                                                           | —                                            | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (the `build.rs` gate validates these automatically) |
| **Warning (W prefix)**              | —                                                                        | —                                                                                                                                                          | —                                                                                                                                                                           | —                                            | —                                                   | Same as above; note that it is not included in the error count                                                    |

> **Current pain point**: adding a single binary operator requires changes in **6–7 places** (within
> parser/lexer) plus **17 downstream production files containing `BinOp::`**. Whether an omission is
> detected falls into three categories:
>
> - **Caught by the compiler**: locations that perform an **exhaustive `match` on `ast::BinOp`**,
>   where a missing change causes a direct compilation failure. These constitute the majority.
> - **Not caught by the compiler (the true blind spots)**: three categories—the `matches!` macro,
>   `_` fallback arms, and **cross-enum handling**. The first two types of omission manifest as the
>   “new operator being treated as another operator”; the third (`ast::BinOp` ↔ `const_data::BinOp`)
>   is completely silent because the two types compile independently.
> - **L4 does not participate**: `backends/interpreter/` has **zero references** to `BinOp` or
>   `ast`—the interpreter never sees the AST and recognizes only opcodes. Downstream pressure is
>   therefore concentrated in L3, not L4.
>
> Goal: after the grammar-driven migration, reduce this to 1–2 places + 1 automatically generated
> location (see 05); resolve the cross-enum portion through same-source generation (see 05); and
> consolidate the bytecode layer’s third operator enum (`BinaryOp`/`UnaryOp`/`CompareOp`) through
> the opcode generation-time gate (see 06 F8).

### Routing Table B: Compiler Mechanisms

| What to Add                                                   | Location                                                                                                                                                                   | Locations That Must Be Updated                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compilation stage**                                         | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                 | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces completion), and CI stage-coverage tests                                                                                                                                        |
| **Cross-stage check layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                          | Register it in the stage table + update `layers/README.md` (**the call-order table must correspond line by line to the call sites in `checker.rs`**) + fold its outputs into `Obligations`                                                                                                                           |
| **Opcode**                                                    | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; all touchpoints are consolidated into the single `middle/` directory during the bytecode-domain merge) | **5 locations**: `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the `From<BytecodeFile>` decoding match, and `translate_*` in `translator.rs`. Only 2 are forced by exhaustive compiler matches; omissions in the other 3 fail only when a `.42` artifact is run. A generation-time gate is required (see 06) |
| **CLI subcommand**                                            | `Commands` enum in `main.rs`                                                                                                                                               | The `pub` entry point in `lib.rs` (currently 7) and `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                               |
| **LSP capability**                                            | Add a handler under `lsp/handlers/`                                                                                                                                        | `handle_request` in `lsp/server.rs` (currently 274 lines with 13 repetitions of boilerplate) and the state in `lsp/world.rs`                                                                                                                                                                                         |
| **Standard-library API**                                      | `src/std/*.rs`                                                                                                                                                             | **Automatic gates already exist**: byte-for-byte comparison by `gen_interfaces.rs` + marked-range drift detection by `gen_docs.rs`. This is the most mature pattern in the project and should be extended to the opcode and type tables                                                                              |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions That Must Be Eliminated

| Reverse Dependency                                                       | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Resolution                                                                                                                                | Owning Document |
| ------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 occurrences, in the same function**)        | **Eliminated**—in 6.4.3, the operator-interface specification was changed to an injected probe (`parser/probe.rs`), so parser no longer uses typecheck (later renamed to sema in 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                                  | Completed (6.4.3)                                                                                                                         | 03              |
| Hard-coded predicate names in parser                                     | **Eliminated**—the closed set was removed with `BuiltinProbe` in 6.6.9, and `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`), where it is answered only through injected probes; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                    | Completed (6.6.9)                                                                                                                         | 03              |
| **Duplicate implementations created to avoid cross-module dependencies** | **Eliminated**—6.4.4 merged them into the single implementation `name_used_as_type` (`src/ast/mod.rs`, moved when AST was promoted to the top level in 6.7.1a); the duplicate on the declarations side was deleted                                                                                                                                                                                                                                                                                                                  | Completed (6.4.4)                                                                                                                         | 03              |
| checker → internal functions in layers                                   | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` (consumed internally by this layer), and `checker/refinement.rs` has zero references to either (measured by grep on 2026-11-29)                                                                                                                                                                                                                                                                                                  | Completed (promoted to the public API of `sema/layers/termination`)                                                                       | 02              |
| 3 parallel type representations                                          | **Mostly converged (6.2/6.3)**—bytecode and `Image::type_table` now use `MonoType`; the `From<MonoType> for IrType` bridge was removed; and dead variants of `ast::Type` were cleaned up. What remains is the coexistence of `ast::Type` (the syntax-layer carrier) and `MonoType` (the semantic-layer carrier), with conversion through the single point `impl From<ast::Type> for MonoType` (`types/mono.rs`)                                                                                                                     | Completed (6.2/6.3); the two remaining representations are layered syntax/semantic carriers, and conversion has a single designated point | 03              |
| Hand-written synonym table                                               | Eliminated—6.1.2 deleted 22 lowercase spelling aliases (S11.1 later moved the DateTime compatibility alias; issue #513); `from_builtin_name` is now `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                                            | Completed (6.1.2 + S11.1)                                                                                                                 | 03              |
| **3 parallel operator enums**                                            | **Cross-validation and gates implemented; production aliases eliminated**—8.3.1 introduced same-source cross-validation between the two `BinOp` enums (`pratt/tests/operator_sources.rs` acts as a proof gate); the bytecode side is checked against the opcode generation-time gate (S6.2); import aliases remain only in test files. **The three enum bodies still coexist**: `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (plus `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Full unification awaits a design round (same-source generation or a single-source mapping form)                                           | 03 / 05         |
| `include!`                                                               | Eliminated (5.1: `checker.rs` changed to a real `mod semantic_tokens`)                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Complete                                                                                                                                  | —               |

## Guidance for Future Extensions

### Checklist for Adding a Language Feature

1. **Consult Routing Table A first** to determine the location. Do not choose files intuitively.
2. **Types come first**: if the feature involves types, follow the single representation in 03; do
   not add a third representation.
3. **Keep gates synchronized**: diagnostic-code changes must simultaneously modify `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table**—`build.rs` enforces consistency among all
   three.
4. **Register the stage**: if the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Check reverse dependencies**: new code must not make L2 depend on L3 or L4 depend on L1/L2.
6. **Wire up tests**: every new test directory must also have a `mod` declaration in its parent
   module; otherwise, it will not run—the newly added CI check will catch this.

### Adding a “Layer” (Such as a Future Static Check)

1. Create the module under `sema/layers/`; it **must not depend on a layer with a higher number**.
2. Fold its outputs into `Obligations`, which are consumed uniformly by the orchestration layer.
3. Update `sema/layers/README.md` so that it **describes the actual layer order** (use line numbers
   from the current tree, with function names/driver points as location anchors).
4. Register it in the `Stage` enum and explicitly declare in `Program::stages()` which modes run it.

---

## Where to Find the Maintenance Mechanism

The anti-regression gates (CI checklist, decision procedure, and three prohibitions) have moved to
[08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This article only answers “where things go”: dependency-direction rules, the target directory
structure, the feature-routing table, and naming conventions.

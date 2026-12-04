# Feature Routing and Dependency Standards

> **Ancillary design document**. This document accompanies
> [RFC-039 Compiler Architecture Restructuring](../../rfc/accepted/039-compiler-architecture.md),
> defining the **module boundaries, dependency directions, target directory structure, feature
> routing table, and regression-prevention mechanism** within the four-layer model.
>
> The four-layer model itself, glossary, execution phases, and acceptance criteria are covered in
> the main RFC-039 text. See the remaining documents in this directory for detailed layer design.

## Dependency Direction Standards

The following rules are enforced by CI checks (see [Regression-Prevention Mechanism](#防反弹机制)):

| Rule                                                               | How It Is Checked                                                                                                            | Current Status                                                                                                                                                                                                                                                 |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `include!` is forbidden                                            | `grep -rn 'include!' src/` must return 0                                                                                     | 0 occurrences (eliminated in 5.1: `checker.rs` was changed to use a true `mod`)                                                                                                                                                                                |
| L2 must not `use` L3                                               | `check-boundary.py` B2: scan `src/frontend/core/{lexer,parser}/` and `src/ast/` for `use ...(sema\|types\|middle\|backends)` | **0 occurrences** (cleared after WBS 6.4.3 changed the operator specification to an injected probe; sole exemption = the two `// reason:` occurrences in `pratt/tests/operator_sources.rs`—the 8.3.1 same-source cross-check requires sema specification data) |
| L3/L4 must not `use` L2                                            | Scan `sema/`, `proof/`, `middle/`, and `backends/` for `use ...frontend::{lexer,parser,module}`                              | Currently 0; the baseline is 0 (AST is a top-level domain, so no exemption clause is needed)                                                                                                                                                                   |
| L4 must not refer back to L1/L2                                    | `check-boundary.py` B3: scan L3/L4 directories for `use ...frontend::core::{lexer,parser}`                                   | Baseline 0 (data-path `lexer::tokens` exemption and test-directory exemption)                                                                                                                                                                                  |
| The opcode vocabulary has a single owner: `middle/bytecode/`       | `check-boundary.py` B5: scan all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`    | Complete (D1 6.7.1b migration finalized: the 80 constants have a single owner; a definition anywhere else is a violation)                                                                                                                                      |
| Cross-layer `pub(crate)` leakage may only decrease, never increase | Count and include in the baseline file                                                                                       | Cross-layer leakage still exists; the current count is calculated and reported by `scripts/ci/check-boundary.py` (total + per-directory counts)                                                                                                                |
| Hard-coded type/predicate names are forbidden                      | `check-boundary.py` B6: scan `src/frontend/core/{parser}/` and `src/ast/` for string literals containing built-in type names | 0 occurrences (cleared in 6.6.9: the closed set was removed with `BuiltinProbe`; `CONST_PARAM_TYPES` was moved back to L3 and is now answered through injected probes)                                                                                         |

## Target Directory Structure (After Construction Is Complete)

The following is the shape after **all construction phases are complete**, not the target of the
first step. See the mapping table below for the gap between the current and target shapes.

```
src/
├── driver/                        # L1 orchestration: the sole decision point
│   ├── mod.rs                     #   Driver, run()
│   ├── stage.rs                   #   Stage enum (exhaustively matchable) + StageScope
│   ├── program.rs                 #   Program: SingleFile / MultiFile / Check / Lsp / Embedded / WasmPlayground
│   ├── obligations.rs             #   Obligations ledger + assert_drained()
│   ├── unit.rs                    #   Unit: a single compilation unit (path + source + tokens + ast + type_result + ir)
│   └── diagnostics.rs             #   Cross-phase diagnostic aggregation + exit-code decision
│
├── frontend/                      # L2 lexing and parsing
│   ├── lexer/                     #   Declarative: numbers unified as scan_radix(base),
│   │   ├── mod.rs                 #     sole escape-decoding implementation (merge the 3 copies in literals.rs)
│   │   ├── number.rs              #     replaces 4 line-by-line identical radix scanners
│   │   ├── escape.rs              #     sole escape decoder
│   │   ├── string.rs              #     string / multiline string
│   │   ├── fstring.rs             #     f-string; interpolation now advances into parser, without nested tokenize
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
│       ├── consistency.rs         #     lock / vendor consistency (merge ~60 lines of near-duplicate code)
│       └── discover.rs            #     discovery strategy following use references
│
├── ast/                           # sole AST + sole type carrier (top-level domain, peer to parser; see 03)
│   ├── mod.rs
│   ├── expr.rs                    #   Expr (after consolidation; see 03 for handling dead variants)
│   ├── stmt.rs                    #   StmtKind (remove signature_params)
│   ├── type_.rs                   #   sole type structure Type + NameKind (26 → post-consolidation variant set)
│   └── pattern.rs
│
├── sema/                          # L3 upper half: types and static analysis (currently typecheck/)
│   ├── types/                     #   MonoType working representation + solving (see the two roles in 03)
│   │   ├── mod.rs
│   │   ├── repr.rs                #     MonoType definition (working representation)
│   │   ├── universe.rs            #     UniverseLevel (currently in mono.rs)
│   │   ├── infer.rs               #     inference entry point
│   │   ├── solver.rs              #     unify / substitute
│   │   └── eval/                  #     constant evaluation (including the sole const_data)
│   │       ├── mod.rs
│   │       ├── const_data.rs      #     sole ConstExpr; sole operator source (merge the current 2 sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   expression / statement inference
│   │   ├── mod.rs                 #     StatementChecker
│   │   ├── call/                  #     split infer_call_expr (see the split axis in 03/04)
│   │   │   ├── mod.rs             #       dispatch by "callee shape"
│   │   │   ├── construct.rs       #       sum-type construction / generic-type construction
│   │   │   ├── generic.rs         #       explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       overload / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   module-level checks (after splitting the current checker.rs)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     annotation type-name validation + is_predicate_head (a genuine submodule of the current checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     import/export / unused imports
│   │   └── semantic_tokens.rs     #     semantic token collection (a genuine submodule of the current checker)
│   ├── refine/                    #   refinement types (currently the single checker/refinement.rs file, 1107 lines)
│   │   ├── mod.rs                 #     collect_refined_binding_checks
│   │   ├── binding.rs             #     revalidate_refined
│   │   ├── call_arg.rs            #     check_call_arg_refinements
│   │   ├── return_.rs             #     check_return_refinement
│   │   └── walk.rs                #     refined_walk_* + RefinedWalkCtx
│   └── layers/                    #   cross-cutting analysis
│       ├── README.md              #     must describe the actual layer order, not the intended layer order
│       ├── ownership.rs
│       ├── termination.rs
│       ├── predicate.rs
│       └── equivalence.rs
│
├── proof/                         # L3: proofs and verification support (promoted from typecheck/proof/ to top level; the driver obligations ledger holds proof_calls; the three sema layers share an SMT backend, so it is promoted for cross-layer consumption)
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
│   ├── lower/                     #   AST → IR (after splitting the current ir_gen.rs)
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
│   │   └── synth.rs               #     the only place allowed to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   passes on IR
│   │   ├── mono/                  #     monomorphization (remove 415 lines of leftover closure code)
│   │   ├── dce/                   #     post-mono dead-code elimination (root-set mark-sweep)
│   │   └── ...
│   ├── codegen/                   #   IR → bytecode lowering
│   │   ├── mod.rs                 #     CodegenContext
│   │   ├── translator.rs
│   │   └── operand.rs             #     u8 stack slots (no real register file)
│   └── bytecode/                  #   bytecode domain: opcode vocabulary + container + encoding/decoding
│       ├── opcode.rs              #     sole opcode vocabulary (+ generation-time gate)
│       ├── file.rs                #     BytecodeFile serialization (MAGIC / VERSION)
│       ├── mod.rs                 #     BytecodeModule facade + Display
│       ├── instr.rs               #     BytecodeInstr
│       ├── instr_meta.rs          #     opcode() + size() (same file for convenient differential testing)
│       ├── decode/                #     decoding (split from the current 1400-line From implementation)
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
│   │   ├── heap.rs                #     L4-internal sharing: heap layout
│   │   └── value.rs               #     L4-internal sharing: runtime value
│   ├── interpreter/               #   interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #     opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #     split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + mixed .yx)
├── util/                          # cross-layer utilities (diagnostics, span, cache, i18n; retain existing names—the Go "avoid util" guidance cited in 08 is only moderately applicable; renaming adds net churn with no domain benefit, so this is recorded as an exception)
├── formatter/                     # formatting
├── lsp/                           # language server
├── repl/                          # REPL (if retained, see Section D of 06)
└── package/                       # package management
```

### Responsibilities and Boundary Invariants of Each Directory

| Directory                                 | Responsibility                                                                      | Invariant                                                                                                                                                                                   |
| ----------------------------------------- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Decide which phases to run, how many times to run them, and how failures propagate  | It **must not** be reverse-depended on by L2/L3/L4; the set of phases must be an exhaustively matchable enum                                                                                |
| `frontend/lexer`, `frontend/parser`       | Lexing and parsing; construct `ast/` nodes                                          | They **must not** `use` any layer other than `ast` (`sema` / `middle` / `backends`). Predicate names, type names, and operator semantics must all be passed downward as data                |
| `ast/`                                    | The sole AST and type representation (top-level shared data domain, peer to parser) | There **must not** be a second definition of the same concept; it **must not** `use` other layers (pure data and pure functions only)                                                       |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                           | Perform discovery and registration only; **do not run analysis phases**. The driver schedules analysis                                                                                      |
| `sema/`                                   | Type checking and static analysis                                                   | It **must not** construct IR and **must not** be aware of opcodes                                                                                                                           |
| `proof/`                                  | Proof result types and SMT backend                                                  | The Solver trait is the sole backend abstraction point; it **must not** panic via `.expect()`                                                                                               |
| `middle/ir/`                              | IR definitions and invariants                                                       | IR must satisfy SSA discipline; a green `verify_ssa` is required for merging                                                                                                                |
| `middle/lower/`                           | AST → IR                                                                            | The **only** place in L3/L4 production code allowed to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                              | It may depend only on IR, not `sema`, and **must not** define the opcode vocabulary                                                                                                         |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + encoding/decoding            | The **opcode vocabulary has a single owner**; `backends/` only consumes it and **must not** define it; `sema` is unaware of opcodes                                                         |
| `backends/`                               | Execution                                                                           | It **must not** refer back to L1/L2 and **must not** be aware of the AST                                                                                                                    |
| `middle/passes/mono/`                     | A pass on IR                                                                        | It **must not** reference `frontend`                                                                                                                                                        |
| `middle/passes/dce/`                      | A pass on IR (post-mono reachability removal)                                       | It **must not** reference `frontend`; the root set and removal criteria have a single source in this module                                                                                 |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tool layers (outside the L1-L4 model)                                    | They may consume only the `pub` APIs of L1-L4 and **must not** touch `pub(crate)` (the same leakage count applies to them)                                                                  |

### Current → Target Mapping

| Current                                                                                                                                                                             | Target                                                                                                                                                                                                                                                                                                  | Workstream |
| ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------- |
| `frontend/pipeline.rs` (740 lines, hand-written 5-phase if chain)                                                                                                                   | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                       | 02         |
| `frontend/module/orchestrator.rs` (1528 lines, 4 entry points, 60% branching)                                                                                                       | `frontend/module/` retains only discovery/registration; compilation logic moves to `driver`                                                                                                                                                                                                             | 02         |
| `frontend/compiler.rs` (267 lines)                                                                                                                                                  | Slimmed down to a thin wrapper around `driver`                                                                                                                                                                                                                                                          | 02         |
| `frontend/core/lexer/literals.rs` (1568 lines, 4 radix scanners + 3 escape decoders)                                                                                                | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                      | 05         |
| `frontend/core/parser/pratt/` (hand-written match dispatch, two sets of BP ladders)                                                                                                 | `frontend/parser/grammar/` + one precedence table                                                                                                                                                                                                                                                       | 05         |
| `frontend/core/parser/ast.rs` (1166 lines: definitions of `Expr`/`StmtKind`/`Type`/`Pattern`)                                                                                       | Split into the top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                       | 03 / D1    |
| `frontend/core/parser/statements/declarations.rs` (1015 lines, 8-10 areas of responsibility)                                                                                        | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                       | 05         |
| `typecheck/checker.rs` (4167 lines + three genuine submodules: `checker/annotations.rs` 470 lines, `checker/refinement.rs` 1107 lines, and `checker/semantic_tokens.rs` 1553 lines) | `sema/check/` + `sema/refine/`; change `include!` to a true `mod` (completed in 5.1), move refinement blocks into submodules and consolidate the entry point (completed in 5.2: the entry point is `&self` and returns diagnostics), and move the annotation family into a submodule (completed in 5.3) | 02 / 05    |
| `typecheck/checker/semantic_tokens.rs` (1553 lines, already a genuine submodule of `checker`)                                                                                       | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                         | 02         |
| `typecheck/inference/expressions.rs` (originally a single file)                                                                                                                     | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; merging `statements.rs` and renaming `inference/` will be handled separately)                                                                                                       | 05 / 04    |
| `typecheck/inference/statements.rs` (2887 lines)                                                                                                                                    | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                              | 05         |
| `typecheck/types/mono.rs` (1077 lines, including a synonym table)                                                                                                                   | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                         | 03         |
| `typecheck/types/const_data.rs` (second operator enum)                                                                                                                              | Unify with the operator set of `ast::Type`                                                                                                                                                                                                                                                              | 03         |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                        | Delete                                                                                                                                                                                                                                                                                                  | 06         |
| `typecheck/layers/dispatch.rs` (entire chain has zero callers)                                                                                                                      | Delete                                                                                                                                                                                                                                                                                                  | 06         |
| `typecheck/layers/`                                                                                                                                                                 | `sema/layers/` + change `README.md` to describe the actual layer order                                                                                                                                                                                                                                  | 06         |
| `typecheck/proof/`                                                                                                                                                                  | Promote to the top-level `proof/`                                                                                                                                                                                                                                                                       | 02         |
| `middle/core/ir_gen.rs` (originally a single file, zero tests)                                                                                                                      | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                           | 04         |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                     | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                              | 04         |
| `middle/core/bytecode.rs` (2422 lines, 1400-line `From`) + `middle/passes/codegen/bytecode.rs` (763 lines, serialization)                                                           | Merge into `middle/bytecode/`: `opcode.rs` vocabulary + `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                      | 06         |
| `backends/common/opcode.rs` (83-constant vocabulary)                                                                                                                                | `middle/bytecode/opcode.rs` (eliminating the L3→L4 reverse dependency)                                                                                                                                                                                                                                  | 06         |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                           | Delete `416-830`; retain 340 lines                                                                                                                                                                                                                                                                      | 06         |
| `std/fs.rs`, `std/net.rs`, etc. (native API bindings)                                                                                                                               | Remain in place                                                                                                                                                                                                                                                                                         | —          |
| `repl/` (1152 lines, zero tests, no echo)                                                                                                                                           | Retain or delete; see Section D of 06                                                                                                                                                                                                                                                                   | 06         |

**Renaming directories is not the goal.** Changes fall into two categories:

- **Internal structure that must change:** the **internal structure** of these three files:
  `middle/core/ir_gen.rs` (8448 lines), `typecheck/checker.rs` (4167 lines + genuine submodules of
  470 / 1107 / 1553 lines), and `typecheck/inference/expressions.rs` (5525 lines).
- **Directory hierarchy: renaming.** `typecheck/` → `sema/`, `middle/core/` → `middle/ir/`, split
  `parser/ast.rs` into the top-level `ast/` (with the `Type` definition moved to `type_.rs`), and
  move the opcode vocabulary to `middle/bytecode/`, all as part of P5/P6 (Decision D1). **No phased
  rollout and no “optional” treatment.** The reason is that a directory name is the first signal of
  responsibility: `middle/core/` currently contains three unrelated things—`ir.rs`, `ir_gen.rs`, and
  `bytecode.rs`—so the name no longer works. The AST is consumed by every layer, and placing it
  under `frontend/` would mislead downstream paths. CI checks enforce the boundaries, but **the
  checks refer to the directory responsibility table, so that table must match the actual directory
  names**; otherwise, `check-boundary.py` cannot determine whether code is in the correct location.

### Naming Conventions

| Rule                                                                              | Rationale                                                                                                                                                 |
| --------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                           | Prevents parallel definitions such as “three type representations”                                                                                        |
| The submodule directory of `foo.rs` is called `foo/`                              | Consistent with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                       |
| Cross-layer references must use `pub` APIs, not `pub(crate)` leakage              | The `pub(crate)` leakage **count** is a boundary-erosion metric and may only decrease, never increase; it measures semantic boundaries, not lines of code |
| Do not add `pub` to internal implementations unless they expose a cross-layer API | Reduces the visible API surface                                                                                                                           |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                     | `type` and `fn` are reserved words starting with Rust 2024                                                                                                |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                          | See Section D of 06: expressing a “new version” through parallel copies is a common source of dead code                                                   |

## Feature Routing Table

**Answers the question: “I want to add X; where should I change it?”** This is the most valuable
long-term part of this document set—it does not become obsolete after any single refactoring.

### Routing Table A: Language Features

| What to Add                          | L2 Lexical                                                        | L2 Syntax                                                                                                                                                              | L3 Semantics                                                                                                                                                                 | L3 IR                                           | L4 Execution                                        | Gate/Documentation                                                                                               |
| ------------------------------------ | ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                  | Keyword table in `lexer/state.rs`; add `TokenKind` to `tokens.rs` | Add a BP constant to `pratt/precedence.rs`, add an arm to `infix_info` in `led.rs`, add a mapping to `parse_binary` in `led.rs`, and add a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                                                 | Corresponding lowering under `lower/`           | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                    |
| **Unary operator**                   | Same as above                                                     | Add an arm to `prefix_info` in `nud.rs` + a new parse function + a `UnOp` variant to `ast.rs`                                                                          | `infer_unary`                                                                                                                                                                | Same as above                                   | Same as above                                       | RFC-010 table                                                                                                    |
| **Constant-evaluation operators** ⚠️ | —                                                                 | —                                                                                                                                                                      | **`BinOp` at `types/const_data.rs:234` / `UnOp` at `:321` are a second set of enums parallel to `ast::BinOp`/`ast::UnOp`, with no `From`/`TryFrom` between them whatsoever** | `ir_gen.rs:2317` requires `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                  |
| **Expression form**                  | —                                                                 | Add an `Expr` variant to `ast.rs` + `nud.rs`/`led.rs`                                                                                                                  | Add an infer method to `inference/expressions.rs`                                                                                                                            | Add a module under `lower/exprs/`               | `opcode.rs` or reuse                                | —                                                                                                                |
| **Statement form**                   | —                                                                 | Add a `StmtKind` variant to `ast.rs` + `statements/`                                                                                                                   | `inference/statements.rs`                                                                                                                                                    | `lower/`                                        | Same as above                                       | —                                                                                                                |
| **Type construction**                | —                                                                 | `Type` in `ast.rs` (see 03)                                                                                                                                            | `types/mono.rs` + `solver.rs`                                                                                                                                                | `FunctionCode.params` type                      | Serialization                                       | RFC-011                                                                                                          |
| **Pattern form**                     | —                                                                 | `parse_pattern` + `expr_to_pattern` in `pratt/`                                                                                                                        | `inference/expressions/match.rs` (the `check_pattern` family; the standalone inferencer was removed with #596)                                                               | `compile_pattern` under `lower/`                | `opcode.rs`                                         | RFC-010b                                                                                                         |
| **Diagnostic code**                  | —                                                                 | —                                                                                                                                                                      | —                                                                                                                                                                            | —                                               | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (the `build.rs` gate validates them automatically) |
| **Warning (W prefix)**               | —                                                                 | —                                                                                                                                                                      | —                                                                                                                                                                            | —                                               | —                                                   | Same as above; note that warnings do not count toward the error total                                            |

> **Current pain point**: Adding one binary operator requires changes in **6-7 places** (within
> parser/lexer) plus changes to `BinOp::` in **17 downstream production files**. Whether a missed
> change can be detected depends on three levels:
>
> - **Caught by the compiler:** locations that perform an **exhaustive `match`** over `ast::BinOp`;
>   a missed change directly causes a compilation failure. This accounts for most locations.
> - **Not caught by the compiler (the real blind spots):** the `matches!` macro, `_` fallback arms,
>   and **cross-enum** cases—three categories in total. For the first two, a missed change causes
>   the new operator to be handled as a different operator. For the third (`ast::BinOp` ↔
>   `const_data::BinOp`), the omission is completely silent—the two types compile independently.
> - **L4 is not involved:** `backends/interpreter/` has zero references to `BinOp` or `ast::`—the
>   interpreter never sees the AST and recognizes only opcodes. The downstream burden is therefore
>   concentrated in L3, not L4.
>
> Goal: after the grammar-driven migration, reduce this to 1-2 locations + 1 automatically generated
> location (see 05). The cross-enum portion will be handled through same-source generation (see 05),
> while the third operator enum in the bytecode layer (`BinaryOp`/`UnaryOp`/`CompareOp`) will be
> consolidated through an opcode generation-time gate (see F8 of 06).

### Routing Table B: Compilation Mechanisms

| What to Add                                                      | Location                                                                                                                                                                         | Locations That Must Change in Sync                                                                                                                                                                                                                                                                                     |
| ---------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compilation phase**                                            | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                       | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces updates), and CI phase-coverage tests                                                                                                                                             |
| **Cross-phase checking layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                                | Register it in the phase table + update `layers/README.md` (**the call-order table must correspond line by line with the call sites in `checker.rs`**) + incorporate its outputs into `Obligations`                                                                                                                    |
| **Opcode**                                                       | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; it moves during bytecode-domain consolidation, bringing all touchpoints into the single `middle/` directory) | **5 locations**: `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the `From<BytecodeFile>` decoding match, and `translate_*` in `translator.rs`. Only 2 are enforced by exhaustive compiler matches; omissions in the other 3 fail only when running `.42` artifacts. A generation-time gate is required (see 06) |
| **CLI subcommand**                                               | `Commands` enum in `main.rs`                                                                                                                                                     | The `pub` entry point in `lib.rs` (currently 7) and `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                                 |
| **LSP capability**                                               | Add a handler under `lsp/handlers/`                                                                                                                                              | `handle_request` in `lsp/server.rs` (currently 274 lines, with 13 instances of duplicated boilerplate) and the state in `lsp/world.rs`                                                                                                                                                                                 |
| **Standard-library API**                                         | `src/std/*.rs`                                                                                                                                                                   | **An automatic gate already exists**: byte-for-byte comparison by `gen_interfaces.rs` + marked-region drift detection by `gen_docs.rs`. This is the most mature pattern in the project and should be extended to the opcode and type tables                                                                            |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions That Must Be Eliminated

| Reverse Dependency                                              | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | How to Eliminate                                                                                                                        | Owning Document |
| --------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 locations, in the same function**) | **Eliminated**—the operator interface specification was changed to an injected probe in 6.4.3 (`parser/probe.rs`), so parser no longer `use`s typecheck (later renamed sema after 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                                                              | Complete (6.4.3)                                                                                                                        | 03              |
| Hard-coded predicate names in parser                            | **Eliminated**—the closed set was removed with `BuiltinProbe` in 6.6.9, and `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`), where it is answered only through an injected probe; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                                               | Complete (6.6.9)                                                                                                                        | 03              |
| **Duplication created to avoid cross-module dependencies**      | **Eliminated**—merged into the single implementation `name_used_as_type` (`src/ast/mod.rs`, moved to the top-level AST in 6.7.1a), and the declarations-side copy was removed                                                                                                                                                                                                                                                                                                                                                                                    | Complete (6.4.4)                                                                                                                        | 03              |
| checker → internal functions in layers                          | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` (where they are consumed internally), and `checker/refinement.rs` has zero references to either (measured with grep on 2026-11-29)                                                                                                                                                                                                                                                                                                                            | Complete (moved up to the public API of `sema/layers/termination`)                                                                      | 02              |
| Three parallel type representations                             | **Mostly converged (6.2/6.3)**—bytecode and `Image::type_table` were changed to `MonoType`, the `From<MonoType> for IrType` bridge was removed, and dead variants of `ast::Type` were cleaned up; what remains = `ast::Type` (the syntax-layer carrier) and `MonoType` (the semantic-layer carrier) coexist, with conversion handled at a single point through `impl From<ast::Type> for MonoType` (`types/mono.rs`)                                                                                                                                             | Complete (6.2/6.3); the remaining two representations are the syntax/semantic layer carriers, with conversion centralized as documented | 03              |
| Hand-written synonym table                                      | Eliminated—6.1.2 deleted 22 lowercase spelling aliases (S11.1 later moved the DateTime compatibility alias, issue #513); `from_builtin_name` is now `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                                                                         | Complete (6.1.2 + S11.1)                                                                                                                | 03              |
| **Three parallel operator enums**                               | **Cross-validation and gates are implemented; production aliases have been cleared**—8.3.1 implemented same-source cross-validation of the two `BinOp` enums (`pratt/tests/operator_sources.rs` acts as the proof gate); the bytecode side is paired against opcodes through an opcode generation-time gate (S6.2); import aliases remain only in test files. **The three enum bodies still coexist:** `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (along with `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Complete unification awaits a design round (same-source generation or a mapping table as the single source)                             | 03 / 05         |
| `include!`                                                      | Eliminated (5.1: `checker.rs` was changed to a true `mod semantic_tokens`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Complete                                                                                                                                | —               |

## Guidance for Future Extensions

### Checklist When Adding a Language Feature

1. **Check Routing Table A first** to determine the location. Do not rely on intuition to find the
   file.
2. **Types first**: if the feature involves types, follow the single representation from 03; do not
   add a third representation.
3. **Keep gates in sync**: diagnostic-code changes must simultaneously update `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table**—`build.rs` enforces consistency among all
   three.
4. **Register the phase**: if the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Check reverse dependencies**: new code must not cause L2 to depend on L3 or L4 to depend on
   L1/L2.
6. **Wire up tests**: every new test directory must also have a `mod` declaration in its parent
   module; otherwise, it will not run. The new CI check will catch this.

### When Adding a “Layer” (Such as a Future Static Check)

1. Create a module under `sema/layers/` and **do not depend on layers with higher sequence
   numbers**.
2. Put its outputs in `Obligations`, where the orchestration layer consumes them uniformly.
3. Update `sema/layers/README.md` so that it **describes the actual layer order** (take line numbers
   from the current tree, using function names/driver points as anchors).
4. Register it in the `Stage` enum and explicitly declare the modes in which it runs in
   `Program::stages()`.

---

## Where to Find the Maintenance Mechanism

The regression-prevention gates (CI checklist, decision procedure, and three prohibitions) have
moved to [08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This article only answers “where things belong”: dependency direction standards, target directory
structure, feature routing tables, and naming conventions.

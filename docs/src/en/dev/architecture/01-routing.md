# Feature Routing and Dependency Standards

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) and defines the
> **module boundaries, dependency directions, target directory structure, feature routing table, and
> anti-regression mechanism** within the four-layer model.
>
> The four-layer model itself, glossary, execution phases, and acceptance criteria are covered in
> the main RFC-039 text. See the remaining documents in this directory for the layered detailed
> design.

## Dependency Direction Rules

The following rules are enforced by CI checks (see
[Anti-Regression Mechanism](08-maintenance-mechanism.md)):

| Rule                                                               | How It Is Checked                                                                                                            | Current Status                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `include!` is forbidden                                            | `grep -rn 'include!' src/` should return 0                                                                                   | 0 occurrences (eliminated in 5.1: `checker.rs` was changed to a real `mod`)                                                                                                                                                                                   |
| L2 must not `use` L3                                               | `check-boundary.py` B2: scan `src/frontend/core/{lexer,parser}/` and `src/ast/` for `use ...(sema\|types\|middle\|backends)` | **0 occurrences** (cleared after the operator specification was changed to injection-style probes; the sole exemption = two `// reason:` comments in `pratt/tests/operator_sources.rs`—the same-source cross-check in 8.3.1 requires sema specification data) |
| L3/L4 must not `use` L2                                            | Scan `sema/`, `proof/`, `middle/`, and `backends/` for `use ...frontend::{lexer,parser,module}`                              | Currently 0; baseline is 0 (AST is a top-level domain and therefore needs no exemption clause)                                                                                                                                                                |
| L4 must not reverse-reference L1/L2                                | `check-boundary.py` B3: scan the L3/L4 directories for `use ...frontend::core::{lexer,parser}`                               | Baseline 0 (the `lexer::tokens` data path and test directories are exempt)                                                                                                                                                                                    |
| The opcode vocabulary has a single owner: `middle/bytecode/`       | `check-boundary.py` B5: scan all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`    | Completed (directory-layering migration finalized in 6.7.1b: 79 constants have a single owner, and any definition elsewhere is a violation)                                                                                                                   |
| Cross-layer `pub(crate)` leakage may only decrease, never increase | The count is incorporated into the baseline file                                                                             | Cross-layer leakage still exists; the current count is tallied and reported by `scripts/ci/check-boundary.py` (total + per-directory breakdown)                                                                                                               |
| Hard-coded type/predicate names are forbidden                      | `check-boundary.py` B6: scan `src/frontend/core/{parser}/` and `src/ast/` for string literals containing built-in type names | 0 occurrences (cleared in 6.6.9: the closed set was removed with `BuiltinProbe`, and `CONST_PARAM_TYPES` was moved back to L3, where it is answered through injected probes)                                                                                  |

## Target Directory Structure (After Implementation Is Complete)

The following is the shape **after all implementation phases are complete**, not the target of the
first step. See the mapping table below for the gap between the current and target shapes.

```
src/
├── driver/                        # L1 orchestration: sole decision point
│   ├── mod.rs                     #   Driver, run()
│   ├── stage.rs                   #   Stage enum (exhaustive) + StageScope
│   ├── program.rs                 #   Program: SingleFile / MultiFile / Check / Lsp / Embedded / WasmPlayground
│   ├── obligations.rs             #   Obligations ledger + assert_drained()
│   ├── unit.rs                    #   Unit: a single compilation unit (path + source + tokens + ast + type_result + ir)
│   └── diagnostics.rs             #   Cross-phase diagnostic aggregation + exit-code determination
│
├── frontend/                      # L2 lexing and parsing
│   ├── lexer/                     #   Declarative: numbers unified as scan_radix(base),
│   │   ├── mod.rs                 #     sole escape-decoding implementation (merge the current 3 copies in literals.rs)
│   │   ├── number.rs              #     replaces 4 identical line-by-line radix scanners
│   │   ├── escape.rs              #     sole escape decoder
│   │   ├── string.rs              #     strings / multiline strings
│   │   ├── fstring.rs             #     f-string; interpolation now advances into the parser instead of nesting tokenization
│   │   └── token.rs               #     TokenKind (single source)
│   ├── parser/                    #   Grammar-driven: a single precedence table, no bare magic numbers
│   │   ├── mod.rs                 #     parse_module
│   │   ├── grammar/               #     grammar definitions (added after the grammar-driven conversion)
│   │   ├── pattern.rs             #     parse_pattern + expr_to_pattern
│   │   └── error.rs               #     synchronize() + Error placeholder node
│   └── module/                    #   Multi-file: discovery / registry / roles
│       ├── mod.rs
│       ├── registry.rs            #     ModuleRegistry
│       ├── resolver.rs            #     Resolver
│       ├── roles.rs               #     Script / Bin / Lib / Test / Internal
│       ├── consistency.rs         #     lock / vendor consistency (merge the current ~60 lines of near-duplicate code)
│       └── discover.rs            #     discovery strategy that follows use edges
│
├── ast/                           # Sole AST + sole type carrier (top-level domain, peer to parser; see 03)
│   ├── mod.rs
│   ├── expr.rs                    #   Expr (after consolidation; see 03 for handling dead variants)
│   ├── stmt.rs                    #   StmtKind (remove signature_params)
│   ├── type_.rs                   #   Sole type structure Type + NameKind (26 → smaller variant set after consolidation)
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
│   │       ├── const_data.rs      #     sole ConstExpr; sole source of operators (merge the current 2 sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   expression / statement inference
│   │   ├── mod.rs                 #     StatementChecker location
│   │   ├── call/                  #     split infer_call_expr (see the split axis in 03/04)
│   │   │   ├── mod.rs             #       dispatch by "callee form"
│   │   │   ├── construct.rs       #       sum-type construction / generic type construction
│   │   │   ├── generic.rs         #       explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       overload / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   module-level checks (after checker.rs is split)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     annotation type-name validation + is_predicate_head (now an actual submodule of checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     import/export / unused imports
│   │   └── semantic_tokens.rs     #     semantic token collection (now an actual submodule of checker)
│   ├── refine/                    #   refinement types (currently the single checker/refinement.rs file, 1107 lines)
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
├── proof/                         # L3: proof and verification support (promoted from typecheck/proof/ to top level; the driver's obligations ledger holds proof_calls, the three sema layers share an SMT backend, and it is consumed across layers, so it is promoted to top level)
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
│   ├── lower/                     #   AST → IR (after ir_gen.rs is split)
│   │   ├── mod.rs                 #     AstToIrGenerator
│   │   ├── scope.rs               #     scope and register frame (RAII)
│   │   ├── module_ir.rs
│   │   ├── const_eval.rs
│   │   ├── globals.rs
│   │   ├── stmt.rs
│   │   ├── curry.rs
│   │   ├── loops.rs
│   │   ├── query.rs               #     pure query utilities
│   │   ├── expr/                  #     expression lowering
│   │   └── synth.rs               #     the only place allowed to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   passes over IR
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
│       ├── instr_meta.rs          #     opcode() + size() (same file to facilitate differential testing)
│       ├── decode/                #     decoding (split from the current 1400-line From)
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
│   ├── interpreter/               #   interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #   opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #   split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + .yx hybrid)
├── util/                          # Cross-layer utilities (diagnostics, span, cache, i18n; retain the existing name—the Go "avoid util" reference in 08 is only moderately applicable, renaming causes pure churn with no domain benefit, and is recorded as an exception)
├── formatter/                     # Formatting
├── lsp/                           # Language server
├── repl/                          # REPL (if retained, see Section D of 06)
└── package/                       # Package management
```

### Responsibilities and Boundary Invariants of Each Directory

| Directory                                 | Responsibility                                                                        | Invariants                                                                                                                                                                                  |
| ----------------------------------------- | ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Decide which phases to run, how many times to run them, and how failures propagate    | **Must not** be reverse-depended on by L2/L3/L4; the phase set must be an exhaustively enumerable set                                                                                       |
| `frontend/lexer`, `frontend/parser`       | Lexical and syntactic analysis; construct `ast/` nodes                                | **Must not** `use` any layer other than `ast` (`sema` / `middle` / `backends`). Predicate names, type names, and operator semantics must all flow downward as data                          |
| `ast/`                                    | The sole AST and type representation (top-level shared data domain, peer to `parser`) | **Must not** contain a second definition of the same concept; must not `use` other layers (pure data and pure functions)                                                                    |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                             | Perform discovery and registration only; **do not run analysis phases**; analysis is orchestrated by `driver`                                                                               |
| `sema/`                                   | Type checking and static analysis                                                     | **Must not** construct IR; must not be aware of opcodes                                                                                                                                     |
| `proof/`                                  | Proof result types and SMT backend                                                    | The Solver trait is the sole backend abstraction point; **must not** panic through `.expect()`                                                                                              |
| `middle/ir/`                              | IR definitions and invariants                                                         | The IR must satisfy SSA discipline; a green `verify_ssa` is a prerequisite for merging                                                                                                      |
| `middle/lower/`                           | AST → IR                                                                              | The **only** place in L3/L4 production code allowed to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                                | Depends only on IR, not `sema`; does not define the opcode vocabulary                                                                                                                       |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + encoding/decoding              | **The opcode vocabulary has a single owner**; `backends/` only consumes it and does not define it; `sema` is not aware of opcodes                                                           |
| `backends/`                               | Execution                                                                             | **Must not** reverse-reference L1/L2; is not aware of AST                                                                                                                                   |
| `middle/passes/mono/`                     | Pass over IR                                                                          | Must not reference `frontend`                                                                                                                                                               |
| `middle/passes/dce/`                      | Pass over IR (post-mono reachability deletion)                                        | Must not reference `frontend`; the root-set/deletion criteria live in this module alone                                                                                                     |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tooling layers (outside the L1–L4 model)                                   | Consume only the `pub` APIs of L1–L4; must not touch `pub(crate)` (the same leakage count constrains them)                                                                                  |

### Current → Target Mapping

| Current                                                                                                                                                                        | Target                                                                                                                                                                                                                                                                                                           | Owned By                |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------- |
| `frontend/pipeline.rs` (740 lines, a hand-written if chain across 5 phases)                                                                                                    | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                                | 02                      |
| `frontend/module/orchestrator.rs` (1528 lines, 4 entry points, 60% divergence)                                                                                                 | Leave `frontend/module/` for discovery/registration only; move compilation logic to `driver`                                                                                                                                                                                                                     | 02                      |
| `frontend/compiler.rs` (267 lines)                                                                                                                                             | Reduce to a thin wrapper around `driver`                                                                                                                                                                                                                                                                         | 02                      |
| `frontend/core/lexer/literals.rs` (1568 lines, 4 radix scanners + 3 escape decoders)                                                                                           | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                               | 05                      |
| `frontend/core/parser/pratt/` (hand-written match dispatch, 2 sets of BP ladders)                                                                                              | `frontend/parser/grammar/` + a single precedence table                                                                                                                                                                                                                                                           | 05                      |
| `frontend/core/parser/ast.rs` (1166 lines: `Expr`/`StmtKind`/`Type`/`Pattern` definitions)                                                                                     | Split into the top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                                | 03 / Directory Layering |
| `frontend/core/parser/statements/declarations.rs` (1015 lines, 8–10 responsibilities)                                                                                          | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                                | 05                      |
| `typecheck/checker.rs` (4167 lines + three actual submodules: `checker/annotations.rs` 470 lines, `checker/refinement.rs` 1107 lines, `checker/semantic_tokens.rs` 1553 lines) | `sema/check/` + `sema/refine/`; change `include!` to a real `mod` (completed in 5.1), migrate the refinement block to a submodule and consolidate its entry point (completed in 5.2: the entry point takes `&self` and returns diagnostics), and migrate the annotation family to a submodule (completed in 5.3) | 02 / 05                 |
| `typecheck/checker/semantic_tokens.rs` (1553 lines, already an actual submodule of `checker`)                                                                                  | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                                  | 02                      |
| `typecheck/inference/expressions.rs` (formerly a single file)                                                                                                                  | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; merging `statements.rs` and renaming `inference/` are handled separately)                                                                                                                    | 05 / 04                 |
| `typecheck/inference/statements.rs` (2887 lines)                                                                                                                               | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                                       | 05                      |
| `typecheck/types/mono.rs` (1077 lines, including a synonym table)                                                                                                              | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                                  | 03                      |
| `typecheck/types/const_data.rs` (a second operator enum)                                                                                                                       | Unify its operators with those of `ast::Type`                                                                                                                                                                                                                                                                    | 03                      |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                   | Delete                                                                                                                                                                                                                                                                                                           | 06                      |
| `typecheck/layers/dispatch.rs` (entire chain has zero call sites)                                                                                                              | Delete                                                                                                                                                                                                                                                                                                           | 06                      |
| `typecheck/layers/`                                                                                                                                                            | `sema/layers/` + change `README.md` to the actual layer order                                                                                                                                                                                                                                                    | 06                      |
| `typecheck/proof/`                                                                                                                                                             | Promote to a top-level `proof/`                                                                                                                                                                                                                                                                                  | 02                      |
| `middle/core/ir_gen.rs` (formerly a single file, no tests)                                                                                                                     | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                                    | 04                      |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                                       | 04                      |
| `middle/core/bytecode.rs` (2422 lines, 1400-line `From`) + `middle/passes/codegen/bytecode.rs` (763 lines, serialization)                                                      | Merge into `middle/bytecode/`: `opcode.rs` vocabulary + `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                               | 06                      |
| `backends/common/opcode.rs` (an 83-constant vocabulary)                                                                                                                        | `middle/bytecode/opcode.rs` (eliminate the L3→L4 reverse dependency)                                                                                                                                                                                                                                             | 06                      |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                      | Delete `416-830`; retain 340 lines                                                                                                                                                                                                                                                                               | 06                      |
| `std/fs.rs`, `std/net.rs`, etc. (native API bindings)                                                                                                                          | Remain in place                                                                                                                                                                                                                                                                                                  | —                       |
| `repl/` (1152 lines, no tests, no echo)                                                                                                                                        | Retain or delete; see Section D of 06                                                                                                                                                                                                                                                                            | 06                      |

**Directory renaming is not the goal.** Changes fall into two categories:

- **Internal structures that must change:** the internal structures of the three files
  `middle/core/ir_gen.rs` (8448 lines), `typecheck/checker.rs` (4167 lines + actual submodules of
  470 / 1107 / 1553 lines), and `typecheck/inference/expressions.rs` (5525 lines).
- **Directory hierarchy: renaming.** `typecheck/` → `sema/`, `middle/core/` → `middle/ir/`, split
  `parser/ast.rs` into the top-level `ast/` (the `Type` definition moves into `type_.rs`), and move
  the opcode vocabulary into `middle/bytecode/`, all completed with P5/P6 (directory layering). **No
  phased rollout and no “optional” treatment.** The reason is that a directory name is the first
  signal of responsibility—`middle/core/` currently contains three unrelated things, `ir.rs`,
  `ir_gen.rs`, and `bytecode.rs`, so the name no longer works. AST is consumed by every layer, and
  placing it under `frontend/` would mislead downstream paths. CI checks enforce the boundaries, but
  **the check rules reference the directory responsibility table, and the responsibility table must
  match the actual directory names**; otherwise, `check-boundary.py` cannot determine whether code
  is in the correct location.

### Naming Conventions

| Rule                                                                          | Rationale                                                                                                                                                             |
| ----------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                       | Prevents parallel definitions such as “3 sets of type representations”                                                                                                |
| The submodule directory of `foo.rs` is called `foo/`                          | Consistent with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                                   |
| Cross-layer references must use `pub` APIs, not `pub(crate)` leakage          | The **count** of `pub(crate)` leakage is a boundary-erosion metric; it may only decrease, never increase. This is a semantic boundary metric, not a line-count metric |
| Do not add `pub` to internal implementations unless they are cross-layer APIs | Reduces the visibility surface                                                                                                                                        |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                 | `type` / `fn` are reserved words starting with Rust 2024                                                                                                              |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                      | See Section D of 06: expressing a “new version” through parallel copies is a common source of dead code                                                               |

## Feature Routing Table

**Answers the question: “I want to add X; where should I change it?”** This is the most enduringly
valuable part of this document set—it does not become obsolete after any individual refactoring.

### Routing Table A: Language Features

| What to Add                         | L2 Lexing                                                         | L2 Syntax                                                                                                                                                          | L3 Semantics                                                                                                                                                | L3 IR                                        | L4 Execution                                        | Gate/Documentation                                                                                               |
| ----------------------------------- | ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------- | --------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                 | Keyword table in `lexer/state.rs`; add `TokenKind` to `tokens.rs` | Add a BP constant to `pratt/precedence.rs`; add an arm to `infix_info` in `led.rs`; add a mapping to `parse_binary` in `led.rs`; add a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                                | Corresponding lowering in `lower/`           | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                    |
| **Unary operator**                  | Same as above                                                     | Add an arm to `prefix_info` in `nud.rs` + a new parse function + a `UnOp` variant in `ast.rs`                                                                      | `infer_unary`                                                                                                                                               | Same as above                                | Same as above                                       | RFC-010 table                                                                                                    |
| **Constant-evaluation operator** ⚠️ | —                                                                 | —                                                                                                                                                                  | **`types/const_data.rs:234` `BinOp` / `:321` `UnOp` are a second set of enums parallel to `ast::BinOp`/`ast::UnOp`, with no `From`/`TryFrom` between them** | `ir_gen.rs:2317` needs `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                  |
| **Expression form**                 | —                                                                 | Add an `Expr` variant to `ast.rs` + `nud.rs`/`led.rs`                                                                                                              | Add an infer method to `inference/expressions.rs`                                                                                                           | Add a module under `lower/exprs/`            | `opcode.rs` or reuse                                | —                                                                                                                |
| **Statement form**                  | —                                                                 | Add a `StmtKind` variant to `ast.rs` + `statements/`                                                                                                               | `inference/statements.rs`                                                                                                                                   | `lower/`                                     | Same as above                                       | —                                                                                                                |
| **Type construction**               | —                                                                 | `Type` in `ast.rs` (see 03)                                                                                                                                        | `types/mono.rs` + `solver.rs`                                                                                                                               | `FunctionCode.params` type                   | Serialization                                       | RFC-011                                                                                                          |
| **Pattern form**                    | —                                                                 | `parse_pattern` + `expr_to_pattern` in `pratt/`                                                                                                                    | `inference/expressions/match.rs` (`check_pattern` family; the standalone inferencer was removed with #596)                                                  | `compile_pattern` in `lower/`                | `opcode.rs`                                         | RFC-010b                                                                                                         |
| **Diagnostic code**                 | —                                                                 | —                                                                                                                                                                  | —                                                                                                                                                           | —                                            | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (the `build.rs` gate automatically validates them) |
| **Warning (W prefix)**              | —                                                                 | —                                                                                                                                                                  | —                                                                                                                                                           | —                                            | —                                                   | Same as above; note that it is not included in the error count                                                   |

> **Current pain points:** adding one binary operator currently requires changes in **6–7 places**
> (within parser/lexer) + downstream `BinOp::` handling in **17 production files**. Whether
> omissions are detected falls into three categories:
>
> - **Caught by the compiler:** positions with an **exhaustive `match`** over `ast::BinOp`; an
>   omission directly causes a compilation failure. These account for most cases.
> - **Not caught by the compiler (the real blind spot):** the `matches!` macro, wildcard `_` arms,
>   and the three kinds of cross-enum mismatch. The first two kinds result in “the new operator
>   being treated as another operator”; the third kind (`ast::BinOp` ↔ `const_data::BinOp`) is
>   completely silent—the two types compile independently.
> - **L4 is not involved:** `backends/interpreter/` has zero references to `BinOp` and `ast::`—the
>   interpreter never sees the AST and recognizes only opcodes. Downstream pressure therefore
>   centers on L3, not L4.
>
> Goal: after the grammar-driven conversion, reduce this to 1–2 places + 1 automatically generated
> location (see 05); address the cross-enum portion through single-source generation (see 05), and
> consolidate the bytecode layer’s third operator enum (`BinaryOp`/`UnaryOp`/`CompareOp`) through
> the opcode generation-time gate (see 06 F8).

### Routing Table B: Compilation Mechanisms

| What to Add                                                      | Landing Point                                                                                                                                                                                 | Places That Must Be Updated in Sync                                                                                                                                                                                                                                                                             |
| ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compilation phase**                                            | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                                    | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces completion), and CI phase coverage tests                                                                                                                                   |
| **Cross-phase checking layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                                             | Register it in the phase table + update `layers/README.md` (**the call-order table must correspond line by line with the call sites in `checker.rs`**) + include its outputs in `Obligations`                                                                                                                   |
| **Opcode**                                                       | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; migrate it with the bytecode-domain consolidation, with all touchpoints consolidated into the single `middle/` directory) | **5 locations:** `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the `From<BytecodeFile>` decode match, and `translate_*` in `translator.rs`. Only 2 are forced by exhaustive compiler matches; the other 3 omissions fail only when a `.42` artifact is run. A generation-time gate is required (see 06) |
| **CLI subcommand**                                               | `Commands` enum in `main.rs`                                                                                                                                                                  | The `pub` entry point in `lib.rs` (currently 7), `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                             |
| **LSP capability**                                               | Add a handler under `lsp/handlers/`                                                                                                                                                           | `handle_request` in `lsp/server.rs` (currently 274 lines, with 13 repetitions of boilerplate), state in `lsp/world.rs`                                                                                                                                                                                          |
| **Standard-library API**                                         | `src/std/*.rs`                                                                                                                                                                                | **Automated gates already exist:** byte-for-byte comparison in `gen_interfaces.rs` + marker-range drift detection in `gen_docs.rs`. This is the most mature pattern in the entire project and should be extended to the opcode and type tables                                                                  |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions to Eliminate

| Reverse Dependency                                                | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Elimination Method                                                                                                                    | Owning Document |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 occurrences, in the same function**) | **Eliminated**—the operator-interface specification was changed to an injection-style probe (`parser/probe.rs`), so parser no longer has a `use` of typecheck (later renamed to sema in 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                      | Completed (6.4.3)                                                                                                                     | 03              |
| Hard-coded predicate names in parser                              | **Eliminated**—the 6.6.9 closed set was removed along with `BuiltinProbe`; `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`) and is answered only through injected probes; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                      | Completed (6.6.9)                                                                                                                     | 03              |
| **Duplicates created to avoid cross-module dependencies**         | **Eliminated**—6.4.4 merged them into the single implementation `name_used_as_type` (`src/ast/mod.rs`, moved to the top level in 6.7.1a), and the declarations-side copy was deleted                                                                                                                                                                                                                                                                                                                                           | Completed (6.4.4)                                                                                                                     | 03              |
| checker → internal layer functions                                | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` (consumed internally within this layer), and `checker/refinement.rs` has zero references to either (measured by grep on 2026-11-29)                                                                                                                                                                                                                                                                                         | Completed (promoted to the public API of `sema/layers/termination`)                                                                   | 02              |
| 3 parallel type representations                                   | **Mostly converged (6.2/6.3)**—bytecode and `Image::type_table` now use `MonoType`; the `From<MonoType> for IrType` bridge was removed; dead variants of `ast::Type` were cleaned up. What remains = `ast::Type` (syntax-layer carrier) and `MonoType` (semantic-layer carrier) coexist, with conversion through `impl From<ast::Type> for MonoType` (`types/mono.rs`) at a single point                                                                                                                                       | Completed (6.2/6.3); the remaining two representations are syntax/semantic layered carriers, with conversion centralized at one point | 03              |
| Hand-written synonym table                                        | Eliminated—6.1.2 deleted 22 lowercase spelling aliases (S11.1 subsequently moved out the DateTime compatibility alias, issue #513); `from_builtin_name` is now at `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                         | Completed (6.1.2 + S11.1)                                                                                                             | 03              |
| **3 parallel operator enums**                                     | **Cross-checking and gates are in place, and production aliases are at zero**—8.3.1 added same-source cross-checking of the two `BinOp` sets (`pratt/tests/operator_sources.rs` proof gate); the bytecode side uses the opcode generation-time gate for differential comparison (S6.2); import aliases remain only in test files. **The three enum bodies still coexist:** `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (plus `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Full unification awaits a design round (single-source generation or a mapping table as the single source)                             | 03 / 05         |
| `include!`                                                        | Eliminated (5.1: `checker.rs` changed to a real `mod semantic_tokens`)                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Completed                                                                                                                             | —               |

## Guidance for Future Extensions

### Checklist for Adding a Language Feature

1. **Consult Routing Table A first** and determine the landing point. Do not rely on intuition to
   find the file.
2. **Types first:** if the feature involves types, follow the single representation in 03; do not
   add a third representation.
3. **Gate synchronization:** diagnostic-code changes must update `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table** together—`build.rs` enforces consistency among
   all three.
4. **Phase registration:** if the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Reverse-dependency check:** new code must not cause L2 to depend on L3 or L4 to depend on
   L1/L2.
6. **Test wiring:** a new test directory must also have a `mod` declaration in its parent module, or
   it will not run—the new CI check will catch this.

### Adding a “Layer” (Such as a Future Static Check)

1. Create a module under `sema/layers/`; it **must not depend on a layer with a higher number**.
2. Put its outputs in `Obligations`, where the orchestration layer consumes them uniformly.
3. Update `sema/layers/README.md`—**make it describe the actual layer order** (take line numbers
   from the current tree and use function names/driver points as anchors).
4. Register it in the `Stage` enum and explicitly declare in `Program::stages()` which modes run it.

---

## Where to Find the Maintenance Mechanism

The anti-regression gates (CI checklist, decision procedure, and three prohibitions) have moved to
[08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This article only answers “where things go”: dependency direction rules, target directory structure,
feature routing table, and naming conventions.

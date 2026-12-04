# Functional Routing and Dependency Standards

> **Companion design document**. This article is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) and
> defines the **module boundaries, dependency directions, target directory structure, functional
> routing table, and anti-regression mechanism** within the four-layer model.
>
> For the four-layer model itself, glossary, execution phases, and acceptance criteria, see the main
> RFC-039 text. For detailed layer-by-layer design, see the other documents in this directory.

## Dependency Direction Rules

The following rules are checked by CI (see
[Anti-Regression Mechanism](08-maintenance-mechanism.md)):

| Rule                                                               | How It Is Checked                                                                                                             | Current State                                                                                                                                                                                                                                                |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `include!` is prohibited                                           | `grep -rn 'include!' src/` should return 0                                                                                    | 0 occurrences (eliminated in 5.1: `checker.rs` was changed to a real `mod`)                                                                                                                                                                                  |
| L2 must not `use` L3                                               | `check-boundary.py` B2: scans `src/frontend/core/{lexer,parser}/` and `src/ast/` for `use ...(sema\|types\|middle\|backends)` | **0 occurrences** (cleared after the WBS 6.4.3 operator specification was changed to injected probes; the sole exemption = two `// reason:` entries in `pratt/tests/operator_sources.rs`—the 8.3.1 same-source cross-check requires sema specification data) |
| L3/L4 must not `use` L2                                            | Scans `sema/`, `proof/`, `middle/`, and `backends/` for `use ...frontend::{lexer,parser,module}`                              | Currently 0; the baseline is 0 (AST is a top-level domain and therefore needs no exemption clause)                                                                                                                                                           |
| L4 must not reference L1/L2 in reverse                             | `check-boundary.py` B3: scans L3/L4 directories for `use ...frontend::core::{lexer,parser}`                                   | Baseline 0 (the data-path `lexer::tokens` exemption and test-directory exemption apply)                                                                                                                                                                      |
| The opcode vocabulary has a single owner: `middle/bytecode/`       | `check-boundary.py` B5: scans all of `src/` for opcode constant definitions; the sole owner is `middle/bytecode/opcode.rs`    | Complete (D1 6.7.1b migration settled: 80 constants have a single owner, and defining them anywhere else is a violation)                                                                                                                                     |
| Cross-layer `pub(crate)` leakage may only decrease, never increase | The count is incorporated into the baseline file                                                                              | Cross-layer leakage still exists; the current count is tallied and reported by `scripts/ci/check-boundary.py` (total + per-directory breakdown)                                                                                                              |
| Hard-coded type and predicate names are prohibited                 | `check-boundary.py` B6: scans `src/frontend/core/{parser}/` and `src/ast/` for built-in type-name string literals             | 0 occurrences (cleared in 6.6.9: the closed set was removed along with `BuiltinProbe`, and `CONST_PARAM_TYPES` was moved back to L3, where it is answered through injected probes)                                                                           |

## Target Directory Structure (After Completion of All Implementation Phases)

The following is the shape after **all implementation phases have been completed**, not the target
of the first step. See the mapping table below for the gap between the current and target shapes.

```
src/
├── driver/                        # L1 orchestration: sole decision point
│   ├── mod.rs                     #   Driver, run()
│   ├── stage.rs                   #   Stage enum (exhaustive) + StageScope
│   ├── program.rs                 #   Program: SingleFile / MultiFile / Check / Lsp / Embedded / WasmPlayground
│   ├── obligations.rs             #   Obligations ledger + assert_drained()
│   ├── unit.rs                    #   Unit: a single compilation unit (path + source + tokens + ast + type_result + ir)
│   └── diagnostics.rs             #   Cross-stage diagnostic aggregation + exit-code determination
│
├── frontend/                      # L2 lexing and parsing
│   ├── lexer/                     #   Declarative: numbers unified as scan_radix(base),
│   │   ├── mod.rs                 #     Sole escape-decoding implementation (merge the 3 copies currently in literals.rs)
│   │   ├── number.rs              #     Replaces 4 identical line-by-line radix scanners
│   │   ├── escape.rs              #     Sole escape decoder
│   │   ├── string.rs              #     String / multiline string
│   │   ├── fstring.rs             #     f-string; interpolation now advances into the parser, without nested tokenize
│   │   └── token.rs               #     TokenKind (single source)
│   ├── parser/                    #   Grammar-driven: one precedence table, no bare magic numbers
│   │   ├── mod.rs                 #     parse_module
│   │   ├── grammar/               #     Grammar definitions (added after the grammar-driven implementation)
│   │   ├── pattern.rs             #     parse_pattern + expr_to_pattern
│   │   └── error.rs               #     synchronize() + Error placeholder node
│   └── module/                    #   Multi-file: discovery / registry / roles
│       ├── mod.rs
│       ├── registry.rs            #     ModuleRegistry
│       ├── resolver.rs            #     Resolver
│       ├── roles.rs               #     Script / Bin / Lib / Test / Internal
│       ├── consistency.rs         #     lock / vendor consistency (merge the nearly duplicated 60 lines)
│       └── discover.rs            #     Discovery strategy that follows use
│
├── ast/                           # The sole AST and type carrier (top-level domain, peer to parser; see 03)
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
│   │   ├── universe.rs            #     UniverseLevel (currently within mono.rs)
│   │   ├── infer.rs               #     Inference entry point
│   │   ├── solver.rs              #     unify / substitute
│   │   └── eval/                  #     Constant evaluation (includes the sole const_data)
│   │       ├── mod.rs
│   │       ├── const_data.rs      #     Sole ConstExpr; sole source of operators (merge the current 2 sets)
│   │       ├── eval.rs
│   │       └── dependent.rs
│   ├── infer/                     #   Expression / statement inference
│   │   ├── mod.rs                 #     StatementChecker location
│   │   ├── call/                  #     Split infer_call_expr (see the split axis in 03/04)
│   │   │   ├── mod.rs             #       Dispatch by "callee form"
│   │   │   ├── construct.rs       #       Type construction / generic type construction
│   │   │   ├── generic.rs         #       Explicit type arguments + monomorphization
│   │   │   └── dispatch.rs        #       Overloading / method resolution / arity
│   │   ├── expr.rs
│   │   ├── stmt.rs
│   │   ├── pattern.rs
│   │   ├── scope.rs               #     ScopeManager (sole three-chain model)
│   │   └── bounds.rs              #     BoundsChecker
│   ├── check/                     #   Module-level checks (after splitting checker.rs)
│   │   ├── mod.rs                 #     TypeChecker orchestration
│   │   ├── annotations.rs         #     Annotation type-name validation + is_predicate_head (now an actual submodule of checker)
│   │   ├── signatures.rs          #     collect_function_signature
│   │   ├── type_defs.rs           #     add_type_definition
│   │   ├── imports.rs             #     Imports/exports / unused imports
│   │   └── semantic_tokens.rs     #     Semantic token collection (now an actual submodule of checker)
│   ├── refine/                    #   Refinement types (currently checker/refinement.rs, 1107 lines)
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
├── proof/                         # L3: proof and verification support (promoted from typecheck/proof/ to top level; the driver's obligation ledger holds proof_calls; the three sema layers share an SMT backend, so it was promoted due to cross-layer consumption)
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
│   │   ├── operand.rs             #     Operand (dead variants Temp/Label/Register removed)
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
│   │   └── synth.rs               #     The only place allowed to construct ast::Expr / ast::Stmt / ast::Type
│   ├── passes/                    #   Passes on IR
│   │   ├── mono/                  #     Monomorphization (remove 415 lines of residual closures)
│   │   ├── dce/                   #     Post-mono dead-code elimination (root-set mark-sweep)
│   │   └── ...
│   ├── codegen/                   #   IR → bytecode lowering
│   │   ├── mod.rs                 #     CodegenContext
│   │   ├── translator.rs
│   │   └── operand.rs             #     u8 stack slots (no real register file)
│   └── bytecode/                  #   Bytecode domain: opcode vocabulary + container + encoding/decoding
│       ├── opcode.rs              #     Sole opcode vocabulary (+ generation-time gate)
│       ├── file.rs                #     BytecodeFile serialization (MAGIC / VERSION)
│       ├── mod.rs                 #     BytecodeModule facade + Display
│       ├── instr.rs               #     BytecodeInstr
│       ├── instr_meta.rs          #     opcode() + size() (same file to facilitate differential testing)
│       ├── decode/                #     Decoding (split from the current 1400-line From)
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
│   │   ├── heap.rs                #     L4 internal sharing: heap layout
│   │   └── value.rs               #     L4 internal sharing: runtime value
│   ├── interpreter/               #   Interpreter (sole Executor implementation)
│   │   ├── executor.rs
│   │   ├── debug.rs               #     Opcode dispatch table
│   │   ├── ffi.rs
│   │   └── ops/                   #     Split by instruction family
│   └── runtime/                   #   DAG task scheduler (not a second execution backend)
│       ├── engine.rs
│       └── facade.rs
│
├── std/                           # L4 standard library (Rust implementation + .yx hybrid)
├── util/                          # Cross-layer utilities (diagnostics, span, cache, i18n; retain the existing name—the Go "avoid util" recommendation referenced in 08 applies only moderately; renaming would add churn without domain benefit, so record it as an exception)
├── formatter/                     # Formatting
├── lsp/                           # Language service
├── repl/                          # REPL (if retained, see section D of 06)
└── package/                       # Package management
```

### Responsibilities and Boundary Invariants of Each Directory

| Directory                                 | Responsibility                                                                         | Invariants                                                                                                                                                                                  |
| ----------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `driver/`                                 | Determines which stages to run, how many times to run them, and how failures propagate | **Must not** be depended on in reverse by L2/L3/L4; the set of stages must be exhaustively enumerable                                                                                       |
| `frontend/lexer`, `frontend/parser`       | Lexing and parsing; constructs `ast/` nodes                                            | **Must not** `use` any layer other than `ast` (`sema` / `middle` / `backends`). Predicate names, type names, and operator semantics are all passed down as data                             |
| `ast/`                                    | The sole AST and type representation (top-level shared data domain, peer to `parser`)  | **Must not** contain a second definition of the same concept; does not `use` other layers (pure data and pure functions)                                                                    |
| `frontend/module/`                        | Multi-file discovery, registry, and roles                                              | Performs discovery and registration only; **does not run analysis stages**; the analysis is scheduled by `driver`                                                                           |
| `sema/`                                   | Type checking and static analysis                                                      | **Must not** construct IR; is unaware of opcodes                                                                                                                                            |
| `proof/`                                  | Proof result types and SMT backend                                                     | The Solver trait is the sole backend abstraction point; **must not** panic via `.expect()`                                                                                                  |
| `middle/ir/`                              | IR definitions and invariants                                                          | The IR must satisfy SSA discipline; a green `verify_ssa` is a prerequisite for merging                                                                                                      |
| `middle/lower/`                           | AST → IR                                                                               | The **only** place in L3/L4 production code allowed to construct `ast::Expr` / `ast::Stmt` / `ast::Type` is `synth.rs`; pattern matching and read-only queries do not count as construction |
| `middle/codegen/`                         | IR → bytecode lowering                                                                 | Depends only on IR, not `sema`; does not define the opcode vocabulary                                                                                                                       |
| `middle/bytecode/`                        | Bytecode domain: opcode vocabulary + `.42` container + encoding/decoding               | **The opcode vocabulary has a single owner**; `backends/` may only consume it, not define it; `sema` is unaware of opcodes                                                                  |
| `backends/`                               | Execution                                                                              | **Must not** reference L1/L2 in reverse; is unaware of the AST                                                                                                                              |
| `middle/passes/mono/`                     | A pass on IR                                                                           | Must not reference `frontend`                                                                                                                                                               |
| `middle/passes/dce/`                      | A pass on IR (post-mono reachability removal)                                          | Must not reference `frontend`; the root-set/removal criteria have a single source in this module                                                                                            |
| `formatter/`, `lsp/`, `repl/`, `package/` | Peripheral tool layers (outside the L1–L4 model)                                       | May consume only the `pub` APIs of L1–L4; must not touch `pub(crate)` (the same leakage count constrains them)                                                                              |

### Current → Target Mapping

| Current                                                                                                                                                                            | Target                                                                                                                                                                                                                                                                                               | Assigned To |
| ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| `frontend/pipeline.rs` (740 lines, handwritten 5-stage if chain)                                                                                                                   | `driver/` + `Program::SingleFile`                                                                                                                                                                                                                                                                    | 02          |
| `frontend/module/orchestrator.rs` (1528 lines, 4 entry points, 60% divergence)                                                                                                     | `frontend/module/` retains only discovery/registration; compilation logic moves to `driver`                                                                                                                                                                                                          | 02          |
| `frontend/compiler.rs` (267 lines)                                                                                                                                                 | Slimmed down to a thin wrapper around `driver`                                                                                                                                                                                                                                                       | 02          |
| `frontend/core/lexer/literals.rs` (1568 lines, 4 radix scanners + 3 escape decoders)                                                                                               | `frontend/lexer/{number,escape,string,fstring}.rs`                                                                                                                                                                                                                                                   | 05          |
| `frontend/core/parser/pratt/` (handwritten match dispatch, 2 BP ladders)                                                                                                           | `frontend/parser/grammar/` + a single precedence table                                                                                                                                                                                                                                               | 05          |
| `frontend/core/parser/ast.rs` (1166 lines: definitions of `Expr`/`StmtKind`/`Type`/`Pattern`)                                                                                      | Decomposed into top-level `ast/` (`expr`/`stmt`/`type_`/`pattern`)                                                                                                                                                                                                                                   | 03 / D1     |
| `frontend/core/parser/statements/declarations.rs` (1015 lines, 8–10 responsibility sections)                                                                                       | Split `frontend/parser/` + delete 120 lines of dead legacy syntax                                                                                                                                                                                                                                    | 05          |
| `typecheck/checker.rs` (4167 lines + three actual submodules: `checker/annotations.rs` 470 lines, `checker/refinement.rs` 1107 lines, and `checker/semantic_tokens.rs` 1553 lines) | `sema/check/` + `sema/refine/`; `include!` changed to a real `mod` (completed in 5.1), refinement blocks moved into submodules and entry points consolidated (completed in 5.2: the entry point takes `&self` and returns diagnostics), annotation families moved into submodules (completed in 5.3) | 02 / 05     |
| `typecheck/checker/semantic_tokens.rs` (1553 lines, already an actual submodule of `checker`)                                                                                      | `sema/check/semantic_tokens.rs`                                                                                                                                                                                                                                                                      | 02          |
| `typecheck/inference/expressions.rs` (originally a single file)                                                                                                                    | `sema/inference/expressions/{mod,expr}.rs` + `expressions/call/{mod,args,instantiation,method}.rs` (split in 7.0.4; consolidating `statements.rs` and renaming `inference/` are separate cases)                                                                                                      | 05 / 04     |
| `typecheck/inference/statements.rs` (2887 lines)                                                                                                                                   | `sema/infer/stmt.rs` + `sema/infer/mod.rs`                                                                                                                                                                                                                                                           | 05          |
| `typecheck/types/mono.rs` (1077 lines, including a synonym table)                                                                                                                  | `sema/types/{repr,universe}.rs`                                                                                                                                                                                                                                                                      | 03          |
| `typecheck/types/const_data.rs` (second operator enum)                                                                                                                             | Unify its operators with those of `ast::Type`                                                                                                                                                                                                                                                        | 03          |
| `typecheck/types/inference/types.rs` (45 lines of dead code)                                                                                                                       | Delete                                                                                                                                                                                                                                                                                               | 06          |
| `typecheck/layers/dispatch.rs` (entire chain has zero callers)                                                                                                                     | Delete                                                                                                                                                                                                                                                                                               | 06          |
| `typecheck/layers/`                                                                                                                                                                | `sema/layers/` + change `README.md` to the actual layer order                                                                                                                                                                                                                                        | 06          |
| `typecheck/proof/`                                                                                                                                                                 | Promote to top-level `proof/`                                                                                                                                                                                                                                                                        | 02          |
| `middle/core/ir_gen.rs` (originally a single file, zero tests)                                                                                                                     | `middle/lower/{mod,scope,query,stmt,loops,globals,module_ir,const_eval,curry}.rs` + `lower/expr/{mod,call,access,control,container,lit,op,reference,closure,spawn}.rs` (split in 7.0.1–7.0.3)                                                                                                        | 04          |
| `middle/core/ir.rs` (905 lines)                                                                                                                                                    | `middle/ir/` + `verify.rs`                                                                                                                                                                                                                                                                           | 04          |
| `middle/core/bytecode.rs` (2422 lines, 1400-line `From`) + `middle/passes/codegen/bytecode.rs` (763 lines, serialization)                                                          | Merge into `middle/bytecode/`: `opcode.rs` vocabulary + `file.rs` container serialization + `decode/` (10 modules)                                                                                                                                                                                   | 06          |
| `backends/common/opcode.rs` (83-constant vocabulary)                                                                                                                               | `middle/bytecode/opcode.rs` (eliminating the L3→L4 reverse dependency)                                                                                                                                                                                                                               | 06          |
| `middle/passes/mono/instance.rs` (415 lines of dead code)                                                                                                                          | Delete `416-830`; retain 340 lines                                                                                                                                                                                                                                                                   | 06          |
| `std/fs.rs`, `std/net.rs`, etc. (native API bindings)                                                                                                                              | Remain in place                                                                                                                                                                                                                                                                                      | —           |
| `repl/` (1152 lines, zero tests, no echo)                                                                                                                                          | Retain or delete; see section D of 06                                                                                                                                                                                                                                                                | 06          |

**Renaming directories is not the goal.** Changes fall into two categories:

- **Internal structures that must change:** the **internal structures** of the three files
  `middle/core/ir_gen.rs` (8448 lines), `typecheck/checker.rs` (4167 lines + actual submodules of
  470 / 1107 / 1553 lines), and `typecheck/inference/expressions.rs` (5525 lines).
- **Directory hierarchy: renaming.** `typecheck/` → `sema/`, `middle/core/` → `middle/ir/`,
  splitting `parser/ast.rs` into top-level `ast/` (with the `Type` definition moved into
  `type_.rs`), and moving the opcode vocabulary into `middle/bytecode/` are completed together with
  P5/P6 (decision D1). **Do not phase this work or make it "optional."** The reason is that a
  directory name is the first signal of responsibility: `middle/core/` currently holds three
  unrelated things—`ir.rs`, `ir_gen.rs`, and `bytecode.rs`—so its name is no longer valid. The AST
  is consumed by every layer, and placing it under `frontend/` would mislead downstream paths. CI
  checks guarantee the boundaries, but **the checks reference the directory responsibility table,
  and that table must match the actual directory names**; otherwise, `check-boundary.py` cannot
  determine whether code is in the correct location.

### Naming Conventions

| Rule                                                                            | Rationale                                                                                                                                                                    |
| ------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A concept has exactly one owning module                                         | Prevents parallel definitions such as "3 type representations"                                                                                                               |
| The submodule directory of `foo.rs` is named `foo/`                             | Consistent with Rust 2018 module resolution (`src/frontend/core/typecheck/checker.rs` → `checker/`)                                                                          |
| Cross-layer references must use the `pub` API, not leak through `pub(crate)`    | The **count** of `pub(crate)` leaks is used as a boundary-erosion metric and may only decrease, never increase (this is a semantic boundary metric, not a line-count metric) |
| Internal implementations do not gain `pub` unless they expose a cross-layer API | Reduces the visibility surface                                                                                                                                               |
| Type file names use `type_.rs` and `fn_.rs` to avoid keywords                   | `type` and `fn` are reserved words starting with Rust 2024                                                                                                                   |
| Do not add `xxx_core` / `xxx_new` / `xxx_v2` directories                        | See section D of 06: using parallel copies to express a "new version" is a common source of dead code                                                                        |

## Functional Routing Tables

**These answer "I want to add X; where should I change it?"** This is the part of this documentation
set with the greatest long-term value—it does not become obsolete with any single refactor.

### Routing Table A: Language Features

| What to Add                         | L2 Lexing                                                         | L2 Parsing                                                                                                                                                            | L3 Semantics                                                                                                                                                | L3 IR                                           | L4 Execution                                        | Gate/Documentation                                                                                             |
| ----------------------------------- | ----------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------- | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| **Binary operator**                 | Keyword table in `lexer/state.rs`; add `TokenKind` to `tokens.rs` | Add a BP constant to `pratt/precedence.rs`, add an arm to `led.rs`'s `infix_info`, add a mapping to `parse_binary` in `led.rs`, and add a `BinOp` variant to `ast.rs` | `infer_binary` in `inference/expressions.rs`                                                                                                                | Corresponding lowering under `lower/`           | `opcode.rs` + `bytecode/` + `executor/ops/arith.rs` | RFC-010 table                                                                                                  |
| **Unary operator**                  | Same as above                                                     | Add an arm to `nud.rs`'s `prefix_info` + a new parse function + an `UnOp` variant in `ast.rs`                                                                         | `infer_unary`                                                                                                                                               | Same as above                                   | Same as above                                       | RFC-010 table                                                                                                  |
| **Constant-evaluation operator** ⚠️ | —                                                                 | —                                                                                                                                                                     | **`types/const_data.rs:234` `BinOp` / `:321` `UnOp` are a second set of enums parallel to `ast::BinOp`/`ast::UnOp`, with no `From`/`TryFrom` between them** | `ir_gen.rs:2317` requires `use ast::BinOp as B` | —                                                   | **No gate**—see Routing Table C                                                                                |
| **Expression form**                 | —                                                                 | Add an `Expr` variant to `ast.rs` + `nud.rs`/`led.rs`                                                                                                                 | Add an infer method to `inference/expressions.rs`                                                                                                           | Add a module under `lower/exprs/`               | `opcode.rs` or reuse                                | —                                                                                                              |
| **Statement form**                  | —                                                                 | Add a `StmtKind` variant to `ast.rs` + `statements/`                                                                                                                  | `inference/statements.rs`                                                                                                                                   | `lower/`                                        | Same as above                                       | —                                                                                                              |
| **Type construction**               | —                                                                 | `ast.rs`'s `Type` (see 03)                                                                                                                                            | `types/mono.rs` + `solver.rs`                                                                                                                               | `FunctionCode.params` type                      | Serialization                                       | RFC-011                                                                                                        |
| **Pattern form**                    | —                                                                 | `pratt/`'s `parse_pattern` + `expr_to_pattern`                                                                                                                        | `inference/expressions/match.rs` (the `check_pattern` family; the standalone inferencer was removed with #596)                                              | `lower/`'s `compile_pattern`                    | `opcode.rs`                                         | RFC-010b                                                                                                       |
| **Diagnostic code**                 | —                                                                 | —                                                                                                                                                                     | —                                                                                                                                                           | —                                               | —                                                   | `codes/eNxxx.rs` + `locales/zh.json` + **RFC-013 code table** (automatically validated by the `build.rs` gate) |
| **Warning (W prefix)**              | —                                                                 | —                                                                                                                                                                     | —                                                                                                                                                           | —                                               | —                                                   | Same as above; note that it is not included in the error count                                                 |

> **Current pain point:** Adding a binary operator requires changes in **6–7 places** (within
> parser/lexer) + downstream `BinOp::` changes in **17 production files**. Whether a missed update
> can be detected falls into three levels:
>
> - **What the compiler catches:** locations that perform an **exhaustive `match`** on `ast::BinOp`;
>   a missed update directly causes a compilation failure. These constitute the majority.
> - **What the compiler cannot catch (the true blind spots):** the `matches!` macro, `_` fallback
>   arms, and the cross-enum category. A missed update in the first two categories causes the "new
>   operator" to be handled as a different operator. A missed update in the third category
>   (`ast::BinOp` ↔ `const_data::BinOp`) is completely silent—the two types compile independently.
> - **L4 does not participate:** `backends/interpreter/` has **zero references** to `BinOp` and
>   `ast::`. The interpreter never sees the AST; it recognizes only opcodes. Therefore, downstream
>   pressure is concentrated in L3, not L4.
>
> Goal: after the grammar-driven redesign, reduce this to 1–2 locations + 1 automatically generated
> location (see 05); resolve the cross-enum portion through same-source generation (see 05); and
> consolidate the bytecode layer's third set of operator enums (`BinaryOp`/`UnaryOp`/`CompareOp`)
> through an opcode generation-time gate (see 06 F8).

### Routing Table B: Compilation Mechanisms

| What to Add                                                   | Location                                                                                                                                                                                   | Places That Must Change in Sync                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compilation stage**                                         | Add a `Stage` variant to `driver/stage.rs`                                                                                                                                                 | `Stage::ALL` in `driver/stage.rs`, the corresponding `Program::stages()`, `dispatch` in `driver/mod.rs` (the exhaustive match forces completion), and CI stage-coverage tests                                                                                                                                             |
| **Cross-stage check layer** (such as ownership / termination) | Add a module under `sema/layers/`                                                                                                                                                          | Register it in the stage table + update `layers/README.md` (**the call-order table must correspond one-for-one with the call sites in `checker.rs`**) + merge its output into `Obligations`                                                                                                                               |
| **Opcode**                                                    | `middle/bytecode/opcode.rs` (currently `backends/common/opcode.rs`; during the bytecode-domain consolidation and migration, all touchpoints are consolidated into one `middle/` directory) | **5 locations:** `BytecodeInstr::opcode()`, `size()`, `opcode_name()`, the decode match in `From<BytecodeFile>`, and the `translate_*` functions in `translator.rs`. Only 2 are enforced by exhaustive compiler matches; the other 3 only fail when running a `.42` artifact. A generation-time gate is required (see 06) |
| **CLI subcommand**                                            | `Commands` enum in `main.rs`                                                                                                                                                               | The `pub` entry points in `lib.rs` (currently 7) and `match command` in `main.rs` (currently 373 lines)                                                                                                                                                                                                                   |
| **LSP capability**                                            | Add a handler under `lsp/handlers/`                                                                                                                                                        | `handle_request` in `lsp/server.rs` (currently 274 lines with 13 instances of repeated boilerplate) and state in `lsp/world.rs`                                                                                                                                                                                           |
| **Standard-library API**                                      | `src/std/*.rs`                                                                                                                                                                             | **Automated gates already exist:** `gen_interfaces.rs` performs byte-for-byte comparison, and `gen_docs.rs` detects drift in marked ranges. This is the most mature pattern in the entire project and should be extended to the opcode and type tables                                                                    |

### Routing Table C: Known Reverse Dependencies and Parallel Definitions to Eliminate

| Reverse Dependency                                                | Location                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Elimination Method                                                                                                                     | Owning Document |
| ----------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| parser → typecheck (**only 2 occurrences, in the same function**) | **Eliminated**—the 6.4.3 operator interface specification was changed to injected probes (`parser/probe.rs`), and parser no longer `use`s typecheck (later renamed sema after 6.7.1); the `check-boundary.py` B2 inventory is 0                                                                                                                                                                                                                                                                                                                                  | Completed (6.4.3)                                                                                                                      | 03              |
| Hard-coded predicate names in parser                              | **Eliminated**—the 6.6.9 closed set was removed along with `BuiltinProbe`; `CONST_PARAM_TYPES` was moved back to L3 (`sema/probe.rs`) and is answered only through injected probes; the B6 inventory is 0                                                                                                                                                                                                                                                                                                                                                        | Completed (6.6.9)                                                                                                                      | 03              |
| **Duplication created to avoid cross-module dependencies**        | **Eliminated**—6.4.4 merged the implementations into the single `name_used_as_type` (`src/ast/mod.rs`, migrated when AST was promoted to top level in 6.7.1a), and the declarations-side copy was deleted                                                                                                                                                                                                                                                                                                                                                        | Completed (6.4.4)                                                                                                                      | 03              |
| checker → layers internal functions                               | **Eliminated**—`negate_guard` / `substitute_const_expr` are now defined in `layers/termination.rs` (where they are consumed internally within the layer), and `checker/refinement.rs` has zero references to them (measured with grep on 2026-11-29)                                                                                                                                                                                                                                                                                                             | Completed (moved to the public API of `sema/layers/termination`)                                                                       | 02              |
| 3 parallel type representations                                   | **Mostly converged (6.2/6.3)**—bytecode and `Image::type_table` were changed to `MonoType`, the `From<MonoType> for IrType` bridge was deleted, and dead variants of `ast::Type` were removed. The remainder = `ast::Type` (syntax-layer carrier) and `MonoType` (semantic-layer carrier) coexist, with conversion through the single point `impl From<ast::Type> for MonoType` (`types/mono.rs`)                                                                                                                                                                | Completed (6.2/6.3); the remaining two representations are syntax/semantic layered carriers, with the single conversion point in place | 03              |
| Hand-written synonym table                                        | Eliminated—6.1.2 deleted 22 lowercase spelling aliases (S11.1 subsequently moved out the DateTime compatibility alias, issue #513); `from_builtin_name` is now `mono.rs:1121-1143` (15 canonical names, no aliases)                                                                                                                                                                                                                                                                                                                                              | Completed (6.1.2 + S11.1)                                                                                                              | 03              |
| **3 parallel operator enums**                                     | **Cross-validation and gates are in place, and production aliases have been cleared**—8.3.1 implements same-source cross-validation of the two `BinOp` enums (`pratt/tests/operator_sources.rs` proves the gate); the bytecode side uses an opcode generation-time gate for differential comparison (S6.2); import aliases remain only in test files. **The bodies of all three enums still coexist:** `ast::BinOp` / `types::const_data::BinOp` / `middle::bytecode::BinaryOp` (along with `ast::UnOp` / `const_data::UnOp` / `bytecode::{UnaryOp, CompareOp}`) | Complete unification pending a design round (same-source generation or a single-source mapping table)                                  | 03 / 05         |
| `include!`                                                        | Eliminated (5.1: `checker.rs` was changed to a real `mod semantic_tokens`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Complete                                                                                                                               | —               |

## Guidance for Future Extensions

### Checklist When Adding a Language Feature

1. **Consult Routing Table A first** to determine the landing point. Do not choose a file by
   intuition.
2. **Types first:** If the feature involves types, follow the single representation specified in 03
   from the outset; do not add a third representation.
3. **Synchronize the gates:** Diagnostic-code changes must simultaneously update `codes/eNxxx.rs`,
   `locales/zh.json`, and the **RFC-013 code table**—`build.rs` enforces consistency among all
   three.
4. **Register the stage:** If the feature introduces a new compile-time obligation, register it in
   the `Stage` enum and `Obligations`.
5. **Check reverse dependencies:** New code must not make L2 depend on L3 or L4 depend on L1/L2.
6. **Wire up tests:** Every new test directory must also have a `mod` declaration in its parent
   module; otherwise, it will not run. A newly added CI check will catch this.

### When Adding a "Layer" (Such as a Future Static Check)

1. Create a module under `sema/layers/` that **does not depend on any layer with a higher number**.
2. Place its output in `Obligations`, where the orchestration layer consumes it uniformly.
3. Update `sema/layers/README.md`—**make it describe the actual layer order** (take line numbers
   from the current tree and anchor locations by function name or driver point).
4. Register it in the `Stage` enum and explicitly declare the modes in which it runs in
   `Program::stages()`.

---

## Where to Find the Maintenance Mechanism

The anti-regression gates (CI checklist, decision procedure, and three prohibitions) have moved to
[08-maintenance-mechanism.md](08-maintenance-mechanism.md).

This article answers only one question: "Where does each thing belong?"—dependency direction rules,
target directory structure, functional routing tables, and naming conventions.

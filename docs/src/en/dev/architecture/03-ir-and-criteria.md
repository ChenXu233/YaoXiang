# IR and Equivalence Criteria

> This document describes L3's IR/SSA structures, validation, and snapshots, as well as how a change
> proves that nothing was broken. Type representations are covered in
> [02-frontend.md](02-frontend.md); layering and stages are covered in
> [01-architecture.md](01-architecture.md).

## Structure

`src/middle/ir/ir.rs` defines:

- `ModuleIR`: function table, module initialization sequence, type table, etc.
- `FunctionIR`: `name`, binding identity `def: Option<DefId>`, `params`, `return_type`,
  `generic_params`, `body`.
- `FunctionBody`:
  - `Code { blocks, entry, locals, values, value_slots }`—an ordinary function body;
  - `TypeDecl { body: TypeDeclBody }`—a type declaration body that retains only the field table,
    field types, and type-table entries consumed by the IR.
- `BasicBlock`: a linear instruction sequence plus a terminator instruction.
- `Instruction`: an IR instruction whose operands are `Operand`.
- `Operand`: `Const(ConstValue)` / `Value(ValueId)` / `Local(usize)` / `Arg(usize)` /
  `Global(usize)`; the value table `values` and `value_slots` are indexed identically by `ValueId`.

IR type annotations may only use the resolved subset of `MonoType` (`TypeVar`, `MetaType`,
`Literal`, and `ConstExpr` must not occur; see [02-frontend](02-frontend.md)).

## SSA Discipline

`verify` (`src/middle/ir/verify.rs`) checks the following invariants:

| Invariant               | Description                                                                                                                  |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------- |
| Single definition       | Each `ValueId` is defined only once; `Phi` does not count as a duplicate ordinary definition                                 |
| Dominance               | A definition at a use site must dominate that use site; every predecessor of a `Phi` must have a corresponding incoming edge |
| Predecessor consistency | The number of incoming edges to `Phi` equals the number of predecessors, and each edge comes from the correct basic block    |
| Jump targets            | Branch and jump targets must refer to an existing block or label                                                             |
| Slot bounds             | Slot numbers must be within the function frame bounds; exceeding the limit is an error rather than truncation                |
| Type consistency        | Instruction operands and result types must be consistent with their `MonoType` annotations                                   |
| Inner isolation         | `TypeDecl` and code bodies, and closure environment slots and function parameter slots, must not contaminate one another     |

Two entry points:

- `verify_loose`: must pass on existing IR; a failure means the IR relies on multiple writes to the
  same slot, so the defect must be fixed first.
- `verify_ssa`: strict SSA mode, requiring single definition and dominance.

The validator is wired into CI and covers the entire corpus. Any new instruction or IR shape must
also add validation.

## Snapshots

`src/middle/ir/tests/snapshots/` stores normalized IR snapshots. The normalization rules
(`normalize.rs`) are:

- Strip `Span`;
- Rename temporary values in order of appearance;
- Relativize global slots;
- Use stable predecessor ordering.

Snapshots are committed to the repository; updates require manual review of the diff. Snapshots are
used only for equivalence criteria C1/C4 and are not runtime inputs.

## Lowering Boundary

- The sole path for constructing IR from an AST is `src/middle/lower/` (`module_ir.rs` / `expr/` /
  `stmt.rs` / `scope.rs`, etc.). No other module under `middle/` may construct IR directly from an
  AST.
- `src/middle/lower/synth.rs` is the only place in L3 production code permitted to construct
  `ast::Expr` / `ast::Stmt` / `ast::Type`. The boundary between synthesized and real ASTs is
  explicit, and implicit callbacks must not bypass it.
- Call-expression generation has already been split by responsibility. New branches should be placed
  in the corresponding stage of `expr/call.rs`, rather than piling logic back into a single
  function.
- Local lambda bindings and the type information for returned closures are completed in a single
  pass within lowering; downstream code should not infer closure body types again.

## Register Allocation

`src/middle/lower/regalloc.rs` implements linear-scan allocation:

- The inputs are SSA values and live intervals, and the outputs are `value_slots` and frame slots;
- `codegen` only reads `value_slots` and does not allocate slots itself;
- After allocation, the slot limit must be satisfied. If the values do not fit, report `E3014` with
  the function body span; silent truncation is forbidden;
- Statement-level reclamation has been removed; reclamation is handled uniformly by the allocator
  and RAII.

## Bytecode Format

`src/middle/bytecode/file.rs`:

- `VERSION = 5`; function records carry `upvalue_count` and `globals`.
- The reader validates according to the version; cross-version compatibility is not a goal.
- No exception table is written: `TRY_BEGIN` / `TRY_END` / `THROW` are undefined, and the language
  has no throw/try/catch.
- The debug section has its own version; a missing debug section is treated as empty.

## Equivalence Criteria

| Category | Change                                                                          | Criterion                                                              |
| -------- | ------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| C1       | Pure relocation (splitting files, changing directories, extracting a submodule) | Zero diff in the normalized IR snapshot                                |
| C2       | Orchestration changes (phase-based organization, unified Driver)                | Same diagnostic set at each entry point + same corpus behavior         |
| C3       | Type-representation convergence                                                 | Same diagnostic codes and messages (order may be normalized)           |
| C4       | IR shape changes (conversion to SSA)                                            | Behavioral equivalence + IR structural invariants                      |
| C5       | Frontend paradigm changes                                                       | AST snapshot + diagnostic code/span + behavior; all three required     |
| C6       | Pure deletion                                                                   | Confirm that there are no references; no equivalence criterion applies |

Criteria are selected based on the layers a change actually touches, not on the size of the change.
A change that crosses layers uses the union of the relevant criteria.

## Three-Layer Criteria

1. **IR static validator** (`src/middle/ir/verify.rs`)
   - `verify_loose`: must pass on existing IR, with no exemptions.
   - `verify_ssa`: strict SSA mode.
   - Checks: single definition, dominance, `Phi` predecessor consistency, jump targets, slot bounds,
     type consistency, and inner isolation.

2. **Normalized IR snapshots** (`src/middle/ir/tests/snapshots/`)
   - Normalization: strip `Span`, rename temporary values in order of appearance, relativize global
     slots, and use stable predecessor ordering.
   - Snapshots are committed to the repository; updates require manual review of the diff.

3. **End-to-end corpus differential** (`tests/baselines/corpus-parity.jsonl`)
   - Compare diagnostic lists, exit codes, stdout, and stderr item by item.
   - Cover both single-file and multi-file corpus cases; every new corpus case must be added to the
     baseline.

## Semantic Fix Routing

Equivalence criteria prove only that “behavior is unchanged.” When behavior needs to change, follow
the semantic-fix routing process. The entry criterion is “whether the old behavior conforms to the
written specification,” not “whether the compiler accepted it previously.”

Types A/B/C may be fixed alongside the change, but none of the following five may be omitted:

1. A failing criterion must already exist and must currently be failing.
2. The externally observable behavior of programs that previously conformed to the specification
   must remain unchanged (diagnostic codes, wording, and exit codes). A previously nonconforming
   path beginning to fail or emit a more explicit diagnostic is itself the correction.
3. Correct the affected prose in place in the same commit (the prose describes only the current
   state), and identify it on the PR's “Error Type” line.
4. Regenerate the baseline in the same commit and manually review the diff.
5. State the RFC/SPEC section number and the minimal counterexample for the behavior in both the
   commit message and the PR.

Types D/E/F—D: user-visible semantics, E: external contract tables, and F: RFC-level design
changes—must first be decided by the user. Whenever the specification is silent or ambiguous, the
change must always be routed to D/E/F; “I think it is more correct” is not an entry criterion.

Classify a change according to its primary error type; list incidental behavior changes within the
same root cause separately on the PR's “D3 Patch Decision” line.

## Regression Gates

| Gate                          | Purpose                                                                               |
| ----------------------------- | ------------------------------------------------------------------------------------- |
| `verify_loose` / `verify_ssa` | IR structure and SSA invariants                                                       |
| Snapshot comparison           | Zero drift in IR text                                                                 |
| Corpus differential           | Zero drift in diagnostics/exit codes/stdout/stderr                                    |
| Direct-drive tests            | The producer and consumer of every mechanism are exercised through a real entry point |
| `check-obligations.py`        | Delivered obligation fields match actual consumption                                  |

Baseline regeneration commands:

```bash
UPDATE_SNAPSHOTS=1 cargo test --lib snapshot -- --ignored
cargo run --quiet --example corpus_probe > tests/baselines/corpus-parity.jsonl
```

Baseline changes must be committed in the same commit; review the diff, not the fact that the gate
is green.

## Two Disciplines

- **Criteria before refactoring**: Establish a failing criterion before touching the implementation;
  a “green-then-red” transition cannot distinguish a fix from a regression.
- **Do not relax criteria for a green light**: A failing criterion indicates an implementation
  defect; report it truthfully. Do not delete tests, add allowlist entries, or grant exemptions. If
  it cannot be done, it cannot be done.

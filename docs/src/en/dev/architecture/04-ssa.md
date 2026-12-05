# IR and SSA

> This document describes L3's intermediate representation structure, SSA invariants, verification
> and snapshots, as well as the boundaries between lowering and register allocation. For the type
> representation, see [03](03-type-unification.md); for the stage contract, see
> [02](02-stage-contract.md).

## Structure

`src/middle/ir/ir.rs` defines:

- `ModuleIR`: the function table, module initialization sequence, type table, etc.
- `FunctionIR`: `name`, binding identity `def: Option<DefId>`, `params`, `return_type`,
  `generic_params`, `body`.
- `FunctionBody`:
  - `Code { blocks, entry, locals, values, value_slots }`—an ordinary function body;
  - `TypeDecl { body: TypeDeclBody }`—a type declaration body that retains only the field table,
    field types, and type-table entries consumed by the IR.
- `BasicBlock`: a linear instruction sequence + a terminating instruction.
- `Instruction`: an IR instruction; its operand is `Operand`.
- `Operand`: `Const(ConstValue)` / `Value(ValueId)` / `Local(usize)` / `Arg(usize)` /
  `Global(usize)`; the `values` and `value_slots` tables are co-indexed by `ValueId`.

Type annotations in the IR may only use the resolved subset of `MonoType` (`TypeVar`, `MetaType`,
`Literal`, and `ConstExpr` must not appear; see 03).

## SSA Discipline

`verify` (`src/middle/ir/verify.rs`) performs pattern-based checks:

| Invariant               | Details                                                                                                                 |
| ----------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Single definition       | Each `ValueId` is defined only once; `Phi` is not counted as a duplicate ordinary definition                            |
| Dominance               | A definition must dominate its use; every predecessor of a `Phi` must have a corresponding incoming edge                |
| Predecessor consistency | The number of incoming edges for `Phi` = the number of predecessors, and each edge comes from the correct basic block   |
| Jump targets            | A branch/jump target must be an existing block or label                                                                 |
| Slot bounds             | Slot numbers must be within the function frame; exceeding the limit is an error rather than a truncation                |
| Type consistency        | Instruction operands and result types must agree with the `MonoType` annotations                                        |
| Inner isolation         | `TypeDecl` and code bodies, and closure environment slots and function parameter slots, must not contaminate each other |

There are two entry points:

- `verify_loose`: Must pass on existing IR; if it does not, the IR depends on multiple writes to the
  same slot, so fix the defect first.
- `verify_ssa`: Strict SSA mode; requires single-definition and dominance properties.

The verifier is integrated into CI and covers the entire corpus; new instructions or IR shapes must
be accompanied by corresponding verification.

## Snapshots

`src/middle/ir/tests/snapshots/` stores normalized IR snapshots. Normalization rules
(`normalize.rs`):

- Strip `Span`;
- Rename temporary values in order of appearance;
- Convert global slots to relative form;
- Use a stable ordering for predecessors.

Snapshots are checked in; updates require manual diff review. Snapshots are used only for
equivalence criteria C1/C4 and are not runtime inputs.

## Lowering Boundaries

- The only construction path from AST to IR is `src/middle/lower/` (`module_ir.rs` / `expr/` /
  `stmt.rs` / `scope.rs`, etc.). Other modules under `middle/` must not directly construct IR from
  the AST.
- `src/middle/lower/synth.rs` is the only place in L3 production code where constructing `ast::Expr`
  / `ast::Stmt` / `ast::Type` is allowed; the boundary between synthesized AST and real AST is
  explicit, and implicit callbacks must not bypass it.
- Call-expression generation has already been split by responsibility; new branches should be placed
  in the corresponding stage of `expr/call.rs`, rather than piling the logic back into a single
  function.
- Type information for local lambda bindings and returned closures is filled in one go within
  lowering; do not guess closure body types again downstream.

## Register Allocation

`src/middle/lower/regalloc.rs` implements linear-scan allocation:

- The inputs are SSA values and live intervals, and the outputs are `value_slots` and frame slots;
- `codegen` only reads `value_slots` and does not allocate on its own;
- The slot limit must be satisfied after allocation; if the allocation does not fit, report `E3014`
  (with the function body span) rather than silently truncating;
- Statement-level reclamation has been removed; reclamation is handled uniformly by the allocator
  and RAII.

## Bytecode Format

`src/middle/bytecode/file.rs`:

- `VERSION = 5`; function records carry `upvalue_count` and `globals`.
- The reader validates according to the version; cross-version compatibility is not a goal.
- There is no exception table: `TRY_BEGIN` / `TRY_END` / `THROW` are undefined, and the language has
  no throw/try/catch.
- The debug section has its own version; a missing debug section is treated as empty.

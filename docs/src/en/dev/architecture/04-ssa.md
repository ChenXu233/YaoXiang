# SSA Transformation of the Intermediate Representation

> **Companion design document.** This article is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria tiers, and execution-stage order are covered in the body of RFC-039;
> the positioning of each companion document is covered in the [index for this directory](index.md).

## Positioning and Scope

This article addresses the IR construction discipline for layer L3 and proposes a construction
method based on “one definition per value” for `src/middle/core/ir_gen.rs` (8,448 lines). **The goal
is not to introduce a new instruction set, but to eliminate three classes of discipline defects that
produce no errors when they fail**:

1. Six hand-written register save/restore pairs separated from their counterparts by dozens of
   lines;
2. Semantic reordering of `arg_regs` shared by six branches within `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This article is responsible for: changes to the IR form (`Operand` / `Instruction`), temporary-value
allocation discipline, explicit cross-layer contracts, splitting call-expression dispatch, and the
wiring of the IR static verifier.

This article is not responsible for: convergence of type representations
([03](03-type-unification.md)), stage contracts and the obligation ledger
([02](02-stage-contract.md)), the definition and gating of equivalence criteria
([07](07-equivalence-oracle.md)), frontend paradigms ([05](05-frontend-paradigm.md)), or cleanup of
dead code and placeholder designs ([06](06-cleanup-inventory.md)). This article repeatedly cites
conclusions from those documents without re-arguing them.

**The criterion category** follows **C4 (IR form changes)** in
[07 Equivalence Criteria](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, rather than exact equality of IR snapshots. SSA transformation necessarily changes the
IR form; forcing snapshot equality would encourage the team to weaken the criteria (the trap
recorded in 07).

**Its position in the RFC-039 stage sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, accepted through behavioral equivalence plus a green `verify_ssa`). The
implementation batch numbers within this article (batches a–d) are distinct from the ordering within
P7: the former is this article's incremental strategy, while the latter is RFC-039's global stage
sequence.

## Feasibility Premises

**Verified facts.** The IR already possesses **all structural prerequisites** required for SSA
construction:

| SSA prerequisite             | Current state in this repository                                                                           | Location                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Explicit CFG                 | `BasicBlock { label, instructions, successors }`                                                           | `BasicBlock` in `src/middle/ir/ir.rs`                                  |
| Explicit entry block         | `FunctionBody::Code { blocks, entry, locals }`                                                             | `FunctionBody` in `src/middle/ir/ir.rs`                                |
| Scope-nesting information    | `LocalSlot::scope_depth` ("0 = function parameter layer, used to disambiguate shadowing in nested scopes") | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Three-address form           | 76 variants, 54 with `dst: Operand`, 3 with `dst: Option<Operand>`                                         | `Instruction` in `src/middle/ir/ir.rs`                                 |
| Per-instruction span         | Every variant has a `span: Span` field                                                                     | Same as above                                                          |
| Annotatable value types      | `LocalSlot::ty: MonoType`                                                                                  | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Slot-count upper-bound check | Table extraction and E3014 budget gate share a single point (`MAX_REGISTERS = 255`)                        | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4 onward) |

**If these prerequisites were absent, the cost estimates in this article would be completely
different.**

**The two decisive points are as follows:**

**First, SSA transformation does not add a capability; it removes a capability dependency.**
Temporary slots are currently **actively designed to be defined multiple times**—the three explicit
rollbacks of `next_temp` in `generate_function_ir` and `generate_block_ir` in
`src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs`. The
first step in SSA transformation is to **delete these three rollbacks**, making `next_temp`
monotonically increasing. After deletion, **every temporary slot naturally has exactly one
definition point**—single definition changes from "a rule that must be checked" into "a mathematical
consequence of the construction method." Batch a only converged the save/restore surface (see
“Defect Class 1”); the three rollbacks were removed together with batch b's 7b.4 (the allocator took
over slot reuse) on 2026-11-22.

**Second, the upper bound on slot count is a hard check, and deleting the rollbacks briefly caused
slot counts to become unbounded (resolved in 7b.4).** The budget gate in `src/middle/lower/scope.rs`
reports E3014 when the count exceeds 255. Running the full corpus after deleting the three
reclamation sites produced two corpora that crossed the limit and triggered E3014:
`src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; peak slot counts for the
remaining corpora rose from 51 to 211. **After 7b.4 landed**: the linear-scan allocator reuses slots
according to live intervals, and the two corpora were measured at **15 / 24 frame slots** (344 / 304
values); the remaining 403/403 corpora are behaviorally equivalent. E3014 has since come to mean
only “frame slots after allocation >255.”

**The combined meaning of these two points is**: lowering already maintains all the bookkeeping
information required for SSA; it merely **reclaims that information**. 7b.4 made the allocator
responsible for slot reuse and removed the reclamation. The main SSA work therefore lies in
splitting `generate_call_expr_ir` and making cross-layer contracts explicit, rather than in building
IR expressive power.

### Prerequisite: Unification of Type Representations

**Verified facts.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`, and `LocalSlot::ty`
(`ir.rs:656`) uses `MonoType`. The third representation is `ir::Type` on the serialization side,
bridged by `impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **the IR contains two type representations simultaneously, and one of them directly
`pub use`s the AST's type.**

SSA transformation must add a `Phi` variant, record a type for every SSA value (for the verifier's
“type consistency” invariant in 07), and determine whether the types of two predecessors are
compatible at a CFG join point. **If type representations have not yet converged, SSA will require a
separate type-compatibility check for every representation**—and the third representation will grow
accordingly.

This is not a question of “which should be done first”; it is a question of **which approach would
produce three sets of type-compatibility logic**.
[03 Type Representation Unification](03-type-unification.md) must first complete the convergence of
`pub use ast::Type` at `ir.rs:3` and remove the bridge at `bytecode.rs:2353`. Item 6 of this
article's change list explicitly records that `ir.rs:3` **is not changed by this article**.

## Current State: Four Classes of Defects

`ir_gen.rs` is not merely an “ugly but functional” file. It is a file that **bets correctness on
meticulous line-by-line human review**:

- The file contains **0 `#[cfg(test)]` blocks and 0 `mod tests` modules** (measured).
- `src/middle/core/tests/mod.rs` declares the `bytecode`, `def_assign`, and `local_slots` modules,
  with 29 tests in total. Of these, `def_assign.rs` and `local_slots.rs` **positively** cover
  ir_gen's DefId allocation and local-slot naming (sentinel-level coverage), while all four
  references to ir_gen in `bytecode.rs` (`421` / `423` / `1028` / `1173`) are **negative
  assertions**—“ir_gen does not produce,” “ir_gen also does not construct,” and “ir_gen's frontend
  does not construct the corresponding IR.”

In other words: ir_gen has 29 sentinel-level tests pinning down local behavior, but **no IR
structural-invariant validation** (dominance, single definition, jump targets, type
consistency)—none of the three modules declared by `middle/core/tests/mod.rs` positively asserts the
overall IR shape.

This file also happens to contain several classes of defects that **compile successfully, pass all
checks, and allow the program to run, but merely produce incorrect values**. Their common property
is: **failure produces no error**.

This is where the highest risk lies. The problem is not that “the function is too long,” nor that
“the naming is confused,” but that **there is no machine-executable enforcement mechanism for this
file's core invariants**.

The contract “save state before generating a nested function body, then restore it afterward;
otherwise names from the inner function will leak into the outer function” is enforced by the type
system: `NestedBodyGuard` in `src/middle/lower/scope.rs` exclusively holds `&mut` access to the
generator, with exactly one implementation each for frame extraction and frame restoration (see
“Defect Class 1”).

**Why simply “adding a verifier is not enough”**: a verifier can **catch** these defects, but it
cannot catch their **causes**. The cause was not “someone missed them while reviewing,” but rather:

> **The current IR form itself permits a slot to be defined multiple times, and ir_gen's
> temporary-register allocator actively depends on this property.**

The concrete evidence is the three statement-level register reclamations (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`)—at the end of every statement, they **roll back** `next_temp` to
the greater of “the last named slot ⋈ `temp_floor`”
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot **is written repeatedly within the same function body**, with the number of
writes, write order, and live intervals all determined by the single manual decision of **when to
roll back**.

Under this form, “single definition” is not a rule that can be imposed incrementally; it **directly
conflicts with the register-allocation strategy**. Therefore, SSA transformation is not merely
adding a check to existing code; it is **replacing the allocation strategy that depends on multiple
definitions**. The good news is that replacing this strategy is inexpensive—see “Feasibility
Premises” above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (Three Reclamations Removed in 7b.4)

**Verified facts.** There are seven entry points that require save/restore when entering a nested
function body. Batch a (7a.2) converged them into one RAII guard: `NestedBodyGuard<'a>` in
`src/middle/lower/scope.rs` (`Deref`/`DerefMut` to the generator, unconditional restoration in
`Drop`, and `#[must_use]`).

| Entry function                       | File                               | Guard form                    | Rollback scope                                             |
| ------------------------------------ | ---------------------------------- | ----------------------------- | ---------------------------------------------------------- |
| `generate_method_ir`                 | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Slot table + span (the three counters are not rolled back) |
| `generate_function_ir`               | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Same as above                                              |
| Nested function-definition call site | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter`      | Slot table + span + three counters                         |
| `generate_lambda_body_ir`            | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter`      | Same as above                                              |
| `generate_anon_binding_ir`           | `src/middle/lower/globals.rs`      | `NestedBodyGuard::enter`      | Same as above                                              |
| `generate_curry_innermost_func`      | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                              |
| `generate_curry_function_ir`         | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                              |

- Frame extraction occurs only in the two constructors (`enter` / `enter_decl`), and frame
  restoration occurs only in `Drop`; while the guard is alive, it exclusively holds `&mut` access to
  the generator, so no second `&mut` is available in scope. Any `?`/early return restores state
  through `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`; from 7b.4 onward,
  `next_temp_reg` only maintains the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was removed together with the three reclamations).
- `enter_decl` does not roll back the three counters: after a function body or method body returns
  to the module initialization flow, subsequent definitions continue from the child body's terminal
  value number. This is the constraint behind C1's zero-drift snapshots and the meaning of “the
  declaration surface only rolls back the table.”

**Unified semantics and a single budget point (from 7b.4 onward)**: `finalize_code_body` in
`src/middle/lower/scope.rs` is the only table-extraction and budget point—it extracts the table
using `frame_slots = named_base + max_live`, reports E3014 with the function-body span if the bound
is exceeded, and defines `MAX_REGISTERS = 255` in exactly one place in the repository. All six
function-body forms (function / method / lambda / anonymous binding / intermediate curry layer /
innermost curry layer) are finalized through it; there is no second definition of “how many slots a
function body should have.”

**The three statement-level reclamations were removed (7a.1 landed together with 7b.4 on
2026-11-22)**: the reclamations were originally hand-copied in `generate_function_ir` /
`generate_block_ir` (with a `result_reg.is_none()` guard) / `generate_lambda_body_ir`; after the
allocator took over slot reuse, they degraded into identity operations, so the guard, `temp_floor` /
`saved_temp_floor`, and the loop-entry/exit bookkeeping in `loops.rs` were deleted as well. Module
init and top-level statements still follow the old monotonic-slot path with `value_mode=false` (the
allocator is not run); their slot numbers and table lengths shift with the number of named slots in
the function body (measured across three snapshots; behavioral equivalence is covered by 403/403).

**Consequences (current form)**: the guard exclusively holds `&mut`, and restoration has exactly one
implementation in `Drop`, so there is no writable location where a restore could be missed; the
temporary-slot dependency on “one slot defined multiple times” disappeared when the reclamations
were removed—value slots are now reused by the linear-scan allocator according to live intervals,
giving the `verify_ssa` single-definition criterion a construction-side foundation.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified facts (audit-time semantics; current locations have been synchronized with the batch-c
split in 7c).** `generate_call_expr_ir` is now located in `src/middle/lower/expr/call.rs` (split out
of `src/middle/core/ir_gen.rs`, which no longer exists), as a single function. Its signature accepts
`func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span` /
`call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is the
resolution-consumption key keyed by PlanId). Internally, multiple branches share the same
`Vec<Operand>` and perform **semantic rewriting** (the line numbers in the table below are from the
audit-time version; after the split, locations are identified by symbol):

| Line        | Semantics                                                                                                                                                      |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `7395`      | Namespace call: flatten according to `slots`, then recollect—named-argument reordering                                                                         |
| `7724`      | Struct construction: unwrap each slot according to `final_args`, then recollect—field reordering                                                               |
| `7835-7848` | Function call: named-argument reordering; `7838-7846` **fills each missing slot with a new register whose value is 0** (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—clone before emitting instructions                                                                          |

The original source of the four reorderings is:

```rust
// 7395
arg_regs = slots.into_iter().flatten().collect();
// 7724
arg_regs = final_args.into_iter().map(|s| s.unwrap()).collect();
// 7835-7848
arg_regs = slots
    .into_iter()
    .map(|s| {
        s.unwrap_or_else(|| {
            let r = self.next_temp_reg();
            instructions.push(Instruction::Load {
                dst: Operand::Local(r),
                src: Operand::Const(ConstValue::Int(0)),
                span: self.cur_span,
            });
            Operand::Local(r)
        })
    })
    .collect();
// 8000
let final_args: Vec<Operand> = arg_regs.clone();
```

The comment in `7835-7848` states: “Uncovered slots: keep them absent and have the type-checking
stage report E1010. For runtime safety, fill with 0 (the normal path never reaches here).”

**Current state of named arguments (after narrowing in 4.9.9)**: before reordering, named arguments
are bound according to the **declaration-time formal-parameter name table**—the shared criterion is
`arg_binding::bind_args_to_params`. The IR-side name table is obtained through `lookup_param_info`,
with sources including this unit's `fn_param_names`, cross-unit method candidate groups
(`method_param_info`, queried using the qualified name from `method_dispatch_name`), and the module
export surface. Cross-unit method arms without overload resolution do not carry named arguments (the
old behavior silently discarded them; the known gap is recorded in 09 under 4.9.9 → 4.9.10). The
“fill with 0” in the table above remains a runtime safety net for positional arguments and fallback
arms, and is unreachable on the normal path.

**This design has two kinds of risk**:

1. **Misalignment produces no error, only an incorrect value.** Each of the six branches
   independently determines the final order of `arg_regs`, and an incorrect ordering assumption in
   any one of them will not panic.
2. **Normalized snapshots are immune to this problem.** 07 has recorded this limitation: after the
   snapshot tool renames temporary values by “first-occurrence order,” “the third argument should
   have used the fifth register” appears exactly the same in the snapshot. **This class of defect
   has no snapshot-level criterion at all during the C4 stage.**

**Additional verification: the struct-construction path's reordering has no duplicate-slot guard.**
`final_args` at `7724` is populated according to “positional arguments enter their slots first, then
named arguments overwrite by field name,” and **there is no duplicate-slot check such as
`slots[idx].is_some()` before overwriting** (unlike the namespace path, which has one at
`7381`)—when a named argument silently replaces a positional argument, there is no panic and no
diagnostic. Furthermore, the argument **evaluation order** (source order) diverges from the final
`arg_regs` order (field-declaration order) here. **The assertions added in 7d.2 cover only the three
“missing-slot” sites, not “duplicate slots”**—named arguments in struct construction can still
silently overwrite positional arguments (this branch is reachable only in a state where type
checking has already reported an error but IR generation continues; the type-checking side's shared
criterion in `bind_record_ctor_args`, rule ③, already rejects this with E1111). This gap requires a
separate fix and is not closed by 7d.

### Defect Class 3: Silent Failure of Span-Keyed Cross-Layer Contracts (**Eliminated**, 2026-10-13 / PlanId Keying)

**Verified facts (audit time).** The repository contains **two** span-keyed cross-layer contracts:

| Contract               | Declaration                                                                                                                   | Production                                                                                                              | Propagation                                                                              | Consumption                                                                                                                |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                     | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (dispatches the statement identity of `walk_stmt`) | `typecheck/types.rs:38` ← propagated by `checker.rs` ← `ir_gen.rs:360` (clone read site) | `ir_gen.rs:3103` (`ReleasePlan::consume`, sole entry point; settlement-complete marker `:1095`)                            |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger unified, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only propagates and merges)   | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held in an `ir_gen.rs` field       | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement-complete marker `:1097`) |

The audit-time form (`ir_gen.rs:1942`, **now nonexistent**) was:

```rust
// NLL Release: insert a Drop instruction at statement boundaries
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

With `if let Some`, **a miss simply remains a miss: there is no else branch, no assertion, and no
counter**. If the two sides compute spans in any slightly different way → **Drop instructions
silently disappear, with zero errors**. The Drop sequence for refinement types is a core carrier of
this project's ownership semantics (`ReleasePlan` is its implementation), and its implementation was
formerly silent.

The same form at `7420` / `7493` (`if let Some(mangled) = self.overload_resolutions.get(span)`)
causes overload resolution to fall back to the default binding.

**Disposition (implemented in 4.5)**: both keys were changed to the structural identity `PlanId`,
and consumption **records accounting on a hit** (the read and accounting occur in the same call). A
non-empty difference is reported as an **E-level `W1090`** at the sole settlement point—“not found”
is no longer silent. The implemented form and criteria are described in [02](02-stage-contract.md)
§2, “Landing Form for Cross-Layer Contract Keys”; these line numbers (`1942` / `7420` / `7493`) are
retained as audit-time evidence and are not current-state pointers.

> **`method_def_ordinals` is not span-keyed (eliminated in 7c.3).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the definition traversal order
> of `base_name`. Its risk was **different**: dependency on definition order—if generation order
> differed from typecheck registration order, the same function name would resolve to a different
> target. See mechanism three under “Additional Mechanisms for Span Keying”: typecheck produces the
> definition name once according to declaration identity, and lowering only reads and consumes it.

### Defect Class 4: Implicit spawn/lambda Handshake (Eliminated in 7c.1)

**Eliminated.** spawn and spawn-for previously required the caller to write `pending_env_vars` /
`pending_env_names` first, after which a synthesized Lambda would consume them; closure bodies
separately relied on `closure_captures` to decide whether a variable was read as an upvalue. These
three fields bet correctness on call order and manual cleanup: a nested synthesized closure could
mistake an outer local slot with the same name for a captured value, and premature return from
closure-body generation could leak capture state into subsequent unrelated lowering.

7c.1 converged synthesized ASTs into `middle/lower/synth.rs`, replacing the three shared fields with
an explicit `SynthEnv` and registering named captures as lexical upvalues. When a nested frame
exits, the state is restored according to symbol-table depth, so error paths no longer leave capture
state behind. See the “`synth.rs` Boundary” section for the resulting structure.

### What SSA Will Not Resolve (Stated Honestly)

| Problem                                                            | Location                                                                                                                                  | Why SSA does not resolve it                                                                                                                                                                                                                 |
| ------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `compile_pattern` complexity                                       | `ir_gen.rs:5390-5687`, **298 lines**, four levels of self-recursion (`5473` / `5504` / `5619` / `5640`), external call site `5270`        | The dispatch complexity of pattern matching (union payloads / tuples / structs / literals / nesting) is **intrinsic to the algorithm**. SSA only turns guards into `Phi` from `JmpIfNot`; it does not reduce the number of guards           |
| `eval_const_expr` complexity                                       | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                   | The expression coverage of constant folding is unrelated to SSA                                                                                                                                                                             |
| Span-keyed failure (**eliminated**)                                | Audit time: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`)—after 4.5, `PlanId` keys + mandatory settlement             | **SSA does not touch this layer at all** (the conclusion remains unchanged). It was independently resolved by the obligation-ledger mechanism in [02](02-stage-contract.md), under mechanism two, “Disposition of the Span-Keying Problem”  |
| Number of `Instruction` variants                                   | 75 (the `Instruction` enum in `ir.rs`; includes the `Phi` introduced by 7b.1a)                                                            | SSA adds `Phi`, for a **net change of +1** (already implemented). A variant maps to a bytecode opcode or is degraded to NOP; it will not decrease because of SSA. Under option A, `Phi` is an IR-only pseudo-instruction and adds no opcode |
| `method_def_ordinals` definition-order dependency (**eliminated**) | Audit time: `ir_gen.rs:224` / `369` / `1692-1702`; implemented in 7c.3, see mechanism three under “Additional Mechanisms for Span Keying” | Similar to span keying but with a different cause; definition names are now produced by typecheck according to declaration identity, and lowering only reads them                                                                           |

## Target Design

### SSA Form Definition

**Design judgment.** The target form is as follows.

#### How to Change the `Operand` Variants

The `Operand` enum in `ir.rs` has five variants. **Repository-wide measurements** (hit counts summed
per file using `git grep -c`, with the full `src/` tree including tests; construction counts refer
to value-position constructions):

| Variant             | Repository-wide measurement                                                                                                                                                                             | Disposition                                                                                        |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------- |
| `Const(ConstValue)` | 35 files / 148 hits                                                                                                                                                                                     | **Retained**, unchanged                                                                            |
| `Value(ValueId)`    | 7 files / 26 hits; **0 production construction sites** when introduced in 7b.1a; from 7b.2 onward, `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)                     | **Retained** (introduced in 7b.1a)                                                                 |
| `Local(usize)`      | 29 files / 417 hits                                                                                                                                                                                     | **Retained, but semantics split** (see below)                                                      |
| `Arg(usize)`        | 8 files / 11 hits                                                                                                                                                                                       | **Retained**, as the implicit definition at function entry (parameters are definitions in block 0) |
| `Global(usize)`     | 16 files / 26 hits                                                                                                                                                                                      | **Retained**, unchanged                                                                            |
| `Temp(usize)`       | **0 construction sites** (the handling arm exists only in `OperandResolver::to_reg` and `is_register` in `codegen/operand.rs`, and was removed with the variant)                                        | **Removed** (dead variant, 7b.1a)                                                                  |
| `Label(usize)`      | **0 construction sites**                                                                                                                                                                                | **Removed** (dead variant, 7b.1a)                                                                  |
| `Register(u8)`      | **0 construction sites** (the comment at the original variant declaration said "Added for codegen", but codegen uses the `OperandResolver` in `codegen/operand.rs` and does not construct this variant) | **Removed** (dead variant, 7b.1a)                                                                  |

`Local(usize)` is split into two variants because it currently **serves two mutually exclusive
semantics**—“the storage location of a named variable” (which may be written multiple times) and “a
compiler temporary register” (which should be written only once):

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA value: densely numbered within a function, uniquely defined
    Value(ValueId),
    /// Storage slot for a named local variable: addressable and allowed multiple definitions (non-SSA portion)
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` is a new `u32` type (`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`),
densely numbered within a function, **monotonically increasing and never rolled back**. The split
and `ValueId` were implemented in 7b.1a (`Operand` enum in `src/middle/ir/ir.rs`); the production
side (`next_temp_reg` changed to produce `Operand::Value`) was implemented in 7b.2 (see the
production form under “Value Identification Scheme”).

#### `Phi` as a New `Instruction` Variant

```rust
/// Join point: every predecessor basic block supplies one definition of this value
/// incoming is ordered by ascending predecessor block label (guaranteed at construction for normalization)
Phi {
    dst: Operand,                                  // Must be Operand::Value
    incoming: Vec<(usize, Operand)>,               // (predecessor label, value from that predecessor)
    span: Span,
},
```

There are three construction constraints (see the first layer of [07](07-equivalence-oracle.md)):

1. `incoming.len() == the number of predecessors of this block`.
2. The label set of `incoming` == the label set of those blocks in `blocks` whose `successors`
   contain this block's label.
3. All `incoming` values have the same `MonoType` (**depends on the type representations having
   converged in 03**).

The implementation status of `verify_ssa` (the first three constraints were completed in 7b.1b):
constraints 1 and 2 require the value table and block-level CFG, and were implemented in **7b.1b**
as the “block-level predecessor count” and “predecessor label set” criteria—the predecessor set is
inferred from `BasicBlock.successors` (`block_predecessors` in `src/middle/ir/verify.rs`); a count
mismatch reports only the count, and only a set mismatch reports the set (the same defect is not
reported twice). Constraint 3, per-input type consistency, was implemented at the same time, with
values obtained from the value table at `values[v].ty`, **reusing the existing `types_compatible`**
(no third type-compatibility check was introduced; convergence of type representations in 03 remains
“Prerequisite (hard) · Prerequisite two,” at which point `ValueInfo::ty` will still be `MonoType`).
All three constraints use the violation category `InvariantKind::PhiConsistency`.

**Three forms in which the type is unavailable (explicitly recorded, never silently allowed)**: an
empty value table ⇒ the basis for judgment does not exist (the constant form for module init /
top-level statements, the `value_mode=false` path); a non-empty value table with an out-of-range
`ValueId` ⇒ a violation is reported; a non-`Value` operand (`Const` / `Local` / `Arg` / `Global`) ⇒
there is no value-table type source, so no judgment is made.

**Measured prerequisites (fulfilled in 7b.3)**: before 7b.3, all production constructions of
`BasicBlock.successors` throughout the repository used `Vec::new()` (block-level predecessors were
always empty, and the predecessor-count and predecessor-set criteria were then borne by synthetic
fixtures). **From 7b.3 onward, block-level `successors` are populated for real by `partition_blocks`
in `src/middle/ir/ir.rs` at every production construction site** (six in `lower` plus one synthetic
function body in codegen all go through this sole entry point; `lower` products contain multi-block
loops / branches, dual edges, and back edges), so the predecessor-count and predecessor-set criteria
have data on real IR—direct-driver tests on real lowering products pin down this
registration-to-consumption loop. The production construction sites of `Phi` remain at 0 (production
belongs to a later batch), and when it lands it will be directly constrained by these criteria.

7b.1a only introduced the variant: there were 0 lowering production construction sites (and there
remain 0; production belongs to a later batch). The consumption side in `translator.rs` was
implemented in **7b.3**: option A expands it at block entry into a sequence of `Move` instructions
(each group placed at the join block's entry, existing `JMP`s between groups skipped, and
incoming-edge jumps redirected to the group's starting point). The `Phi` arm in
`translate_instruction` is an unreachable E8001 defensive arm (`executor` never sees `Phi`).

**Disposition of the guard problem at `3632-3638`**: the current reclamation in `generate_block_ir`
has an `if result_reg.is_none()` guard (the comment at `3626-3631` states: an expression-operand
block whose outer scope may hold sibling argument temporaries that live across blocks). After SSA
transformation, this guard is **no longer needed**—because temporary values are no longer rolled
back, sibling arguments that live across blocks hold their own `ValueId` and cannot be affected by a
rollback. **This is one place where SSA transformation can genuinely simplify the code, rather than
merely renaming things.**

#### Value Identification Scheme

**Design judgment**: do not perform mem2reg, do not use virtual-register numbers, and **perform
explicit renaming only**. The reasons are:

- YaoXiang's `&` / reference / ownership semantics make “which slots can be promoted to memory” a
  **type-system problem**, not a CFG problem. It has been verified that `LocalSlot::ty: MonoType` in
  `ir.rs` carries complete type information, but determining “whether this `MonoType` can be
  promoted to memory” requires the converged type representation from 03 and coordination with
  refinement-type rules. **Performing mem2reg before 03 is guessing.**
- Explicit renaming only requires changing the return-value semantics of `next_temp_reg()` in one
  place (`next_temp_reg` in `src/middle/lower/scope.rs`) and deleting the three rollbacks; it **does
  not touch the control flow of any lowering algorithm**.

The value-table form (**implemented in 7b.1b**): `FunctionBody::Code` gains
`values: Vec<ValueInfo>`, where

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (from an eliminated named slot); None denotes a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // Label of the basic block containing the definition
}
```

The accessors have the same shape as the existing accessors (`impl FunctionIR` in
`src/middle/ir/ir.rs`): `values()` is read-only and returns an empty table on TypeDecl (mirroring
`locals()`); `values_mut()` is mutable and panics on TypeDecl (mirroring `blocks_mut()`).

**Production form (implemented in 7b.2)**: `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` entry in the current function body's value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The implementation is itemized below:

- **Counter isolation**: `ValueId` is issued by an independent counter, `next_value: u32`, starting
  at 0 for each function body, increasing monotonically, and never being rolled back;
  `NestedBodyGuard` saves and restores it together with the value table (one set per function body);
  the three statement-level reclamations only roll back `next_temp` (slots) and do not touch
  `next_value`; each curry layer resets it (one `FunctionIR` per layer). Module init and top-level
  statements have no value table—when `value_mode=false`, `next_temp_reg` degrades to the old
  `Local` slot allocation, leaving the init sequence unchanged.
- **Source of `ty`** (only information already available to lowering; no new type decider is
  invented): literals go through `ConstValue::mono_type()` (converging with the verifier's
  constant-type mapping into a single source); variables and calls obtain it from the type-checking
  result and the bound function's return type at the `generate_expr_ir` entry point; comparison,
  logical, string-family, and forward-propagation forms are completed at function-body finalization
  according to instruction semantics. When unavailable, it explicitly falls back to **unknown
  `MonoType::TypeRef("?")`** (no silent `Int(64)` placeholder; `LocalSlot.ty` is never read). Across
  232 snapshots, 9,425 values were measured: 7,080 had real types and 2,345 were explicitly unknown
  (24.9%); unknowns were concentrated in call, field, index, and container-construction forms.
- **`defining_block`**: takes the current block label during generation; **block splitting was
  implemented in 7b.3** (a real lowering `while` body spans multiple blocks), but the field's value
  is still the generation-time `cur_block_label` (currently always 0), so it does not yet agree with
  the real defining block. 7b.4 did not change this field when regenerating the 232 snapshots (the
  `@block` entries in the `values` section did not drift); correction must be performed in the same
  batch as regeneration of the `values` section and is **explicitly handed over to the `Phi`
  production batch**.
- **`debug_name`**: always `None` (named variables remain `Local` and do not move into the value
  table).
- **Indexing**: `value_slots: Vec<usize>` (index = `ValueId`) is indexed in parallel with `values`
  and records the value-to-frame-slot mapping; from 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`), and codegen's `OperandResolver` only consumes it rather
  than allocating it.

`values` and `locals` coexist: `locals` carries addressable named variables (which may have multiple
definitions), while `values` carries single-definition SSA values. **The existence of `locals` does
not violate SSA**—it is precisely the “storage” portion outside SSA (LLVM's alloca model).

**Normalization with `LocalSlot::origin`**: these are **two dimensions** and must not be
conflated—`LocalSlot::origin` (the **slot-identity** field landed on the origin side in 2.1.4,
recording the generating frame `FrameId` of the slot) answers “which frame does this slot belong
to,” while `ValueInfo.defining_block` answers “in which basic block is this SSA value defined?”
Value identity belongs to `ValueInfo`, and slot identity belongs to `LocalSlot::origin`; 7b.1b only
added the value table and **did not change `LocalSlot::origin`** (measured as zero changes).

#### Change Estimate

| Item                                                                | Estimate                          | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------- | --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `next_temp_reg` modification                                        | ~15 lines                         | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Delete the three statement-level reclamations                       | −15 lines                         | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Converge six save/restore sites into RAII                           | Net ±0 lines                      | See “Item-by-Item Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `ir.rs` structural changes                                          | +120–180 lines                    | `ValueId` / `Phi` / `ValueInfo` / value table; **the first two landed before 7b.1a, and the latter two in 7b.1b** (measured: `src/middle/ir/ir.rs` 7b.1a +37/−3, 7b.1b +36/−0 ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` 7b.1a +63/−14, 7b.1b +162/−13 ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Add the `Phi` arm to `translator.rs`                                | +25–40 lines (for 7b.3)           | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `executor/`                                                         | **Zero changes**                  | Option A: `Phi` is an IR-only pseudo-instruction expanded by `translator.rs` into a Move sequence and does not enter bytecode (decision three)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Call sites changed to produce `Operand::Value` for temporary values | Mechanical replacement (for 7b.2) | **Measured** (`git grep -c` summed per file, full `src/` tree including tests): `Operand::Local(` occurs 415 times in 28 files, including 332 times in 14 files under `src/middle/lower/`; the single production point for temporary values is `next_temp_reg`. **Measured in 7b.2 (baseline revision remeasurement and net landed change)**: 140 call sites of `next_temp_reg()` across 14 files, 35 functions with a `result_reg: usize` parameter chain and 3 `Option<usize>` result positions, 342 occurrences of `Operand::Local(` under `src/middle/lower/`; code diff for `src/` totals +23319/−12495, of which regeneration of 232 IR snapshots accounts for +21866/−11950, while source and tests net +1453/−545 (mechanical replacement, normalize rendering, mono projection, and six direct-driver tests; also includes five error-code artifacts added with the diff) |

### Item-by-Item Disposition Table

| Defect class                                                | Eliminated by SSA             | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                   | Criterion                                                                                                          |
| ----------------------------------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **1. Multiple definitions and manual save/restore**         | **Yes (resolved in 7b.4)**    | The seven nested-function-body entry points were converged into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and the counters), turning “forgot to restore” into a compile error; the three statement-level reclamations were removed with 7b.4 (the allocator reuses slots according to live intervals), and temporary values no longer occupy `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose`/`verify_ssa`                                        |
| **1b. Inconsistent semantics**                              | **Yes (implemented)**         | Unified under `finalize_code_body` in `src/middle/lower/scope.rs`: table extraction according to `frame_slots`, with the E3014 budget check and extraction at the same point and carrying the function-body span, covering all six function-body forms; `MAX_REGISTERS` is defined in exactly one place in the repository                                                                                                     | Corpus differential + zero snapshot drift                                                                          |
| **1c. Criteria for the three statement-level reclamations** | **Yes (implemented in 7b.4)** | The three reclamations, the `result_reg.is_none()` guard in `generate_block_ir`, and the `temp_floor` bookkeeping were removed; slot reuse is now handled by the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                                              | C4: behavioral equivalence (403/403) + invariants                                                                  |
| **2. `arg_regs` semantic reordering**                       | **Partial**                   | SSA turns “using the wrong register” into “using the wrong value ID,” which can be caught by dominance checks, but **the reordering logic itself remains**. Actual elimination depends on splitting the function—each of the six branches performs its own `push`, while ownership of `arg_regs` remains at the top of the function                                                                                           | First-layer dominance invariant (immune to snapshots)                                                              |
| **3. Span-keyed failure**                                   | **No**                        | SSA does not touch it. See “Additional Mechanisms for Span Keying”                                                                                                                                                                                                                                                                                                                                                            | `test_release_plan_spans_consumed` in 07                                                                           |
| **4. Implicit ordering dependency**                         | **No**                        | See “`synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                                     | Guaranteed by code structure and review; the original gate script was canceled by the user's 2026-11-24 decision D |
| `compile_pattern`, 298 lines                                | No                            | See “What SSA Will Not Resolve”                                                                                                                                                                                                                                                                                                                                                                                               | —                                                                                                                  |
| `eval_const_expr`, 191 lines                                | No                            | See “What SSA Will Not Resolve”                                                                                                                                                                                                                                                                                                                                                                                               | —                                                                                                                  |
| 75 `Instruction` variants                                   | No (+1, implemented)          | `Phi` was introduced by 7b.1a; under option A, it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                                         | —                                                                                                                  |

### Register Allocator: Custom Implementation or Existing Crate

**Verified facts (decisive)**:

1. `Operand::Register(u8)` has **0 construction sites throughout the repository**—the variant is no
   longer present in the `Operand` enum in `ir.rs` (removed in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper limit of 255 (E3014 beyond
   it); from 7b.4, `Operand::Value` is resolved by the allocator's `value_slots` output into a frame
   slot (`>255` reports E3014, and no mapping reports E3017 with the instruction span).
3. The output of `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50
   `translate_*` functions distributed across `101-1558`) is
   `BytecodeInstruction::new(opcode, operands)`, with opcodes from `src/backends/common/opcode.rs`
   (83 constants).
4. `src/backends/interpreter/executor/ops/` is the interpreter's opcode-dispatch family.

**Conclusion**: the so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Evaluation of three options**:

| Option                                             | Assessment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `regalloc` / `regalloc2` (from the rustc lineage)  | **Not adopted.** Both take rustc's `Function` trait plus MIR's `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would need to implement the full trait (CFG, liveness, spill slots, scratch space): **500+ lines of adapter code for zero benefit**, because there is no real register file to color. Furthermore, rustc itself uses only linear scan at this point (when `enable-llvm` is disabled)                                                                                                                             |
| `graph-alloc` family                               | **Not adopted.** Same reason, plus a less stable API                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| **Custom linear scan (simplified Chaitin-Briggs)** | **Adopted (implemented in 7b.4).** What YaoXiang actually needs is to map each `ValueId` to a non-conflicting `u8` stack slot according to its live interval (`OperandResolver` already has the `u8` contract and E3014 limit). Implement `src/middle/lower/regalloc.rs`: block-level backward data flow over `successors`, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`, with an out-of-bounds `Budget` result reported as E3014 by `finalize_code_body` (carrying the declaration span) |

**Measured implementation results (7b.4)**: the two corpora that previously exceeded the limit (354
/ 323 monotonic slots) were reduced by allocation to **15 / 24 frame slots** (344 / 304 values); the
remaining 403/403 corpora are behaviorally equivalent. E3014 now means only “frame slots after
allocation >255.” Block-layout and liveness facts were extracted into `src/middle/lower/liveness.rs`
(shared by value-slot allocation and value-release facts), with back-edge forms exposed through the
`wrapped` set. The `Phi` production batch must first recheck `defining_block` (a prerequisite
alongside the back-edge form). **Overflow handling**: `u8`/255 remains an error handled by the
budget gate—this article does not solve “a large function does not have enough registers” (a
downstream consequence of `compile_pattern` recursion depth).

The dev-dependencies at `Cargo.toml:37-39` are only `criterion` / `proptest`; `[dependencies]`
contains no regalloc / petgraph / graphlib—introducing any crate would add a new dependency surface.

### Local-Slot Release Facts (#614)

**Semantic definition**: `Instruction::Drop { src: Operand::Local(slot) }` means “the holder of this
local slot will no longer read it”; it is **one release fact**, not “the object on the slot is
destroyed at this instant.” The interpreter's `DROP` is a no-op (the Nop group in
`src/backends/interpreter/executor/ops/control.rs`), so it has zero impact on VM corpora. AOT
consumers process it according to their own ownership model (release the slot's current object +
write zero), on the premise that “the same slot is not read after the Drop.”

**Release-point criterion** (`build_release_plan` in `src/frontend/core/sema/layers/ownership.rs`):
every local binding has **exactly one** release fact across the entire IR—

- Ordinary binding: at the **exit** of the scope in which it was declared—when `walk_stmts` exits
  the scope, it assigns `VarOp::Drop` to the `PlanId` of that scope's final statement (RFC-009
  §RAII, “automatic release at scope end”);
- `for` iteration variable: at the **end of each iteration** (SPEC syntax §3.9.1, “after each
  iteration ends, the binding created by that iteration is destroyed”)—`walk_for` places both the
  Declare and Drop inside the back edge; if the loop body is empty, it falls back to the boundary of
  the `For` statement itself;
- Formal parameters do not enter the plan (the caller releases them); already-moved bindings do not
  enter the plan (ownership has been transferred).

**Borrow-token consumers are not release boundaries**: automatic borrowing (`&T` arguments) creates
a transient read token for the argument variable and registers a consumer at that call node. Before
the fix, `build_release_plan` also treated “the statement containing the token's final consumer” as
a release boundary, causing the argument to be released on every borrow. Token liveness serves only
borrow-conflict detection (E2018/E2014) and does not participate in ownership release.

**Binding forms not present on the production side**: destructuring assignments (`a, b = ...`) and
`spawn for` iteration variables currently have no release facts and are treated as leaks—they did
not have any previously either (this is not a gap introduced by #614).

**Measured implementation results (#614)**: across snapshots for 233 corpora, `Drop %N` fell from
1,156 to 802 (function bodies 1,147 → 793; the module-init section remains at 9); slots receiving 2
or more Drops fell from 199 to 0, and the maximum per slot from 15 to 1; every slot in an entire IR
has exactly one release fact. Seventy-eight IR snapshot files were regenerated; the difference set
for `test_release_plan_spans_consumed` remains empty (consumption criterion/W1090). See
`src/middle/ir/tests/local_release.rs` for the criterion.

### Value Release Facts (#591)

**Semantic definition**: `Instruction::Drop { src: Operand::Value(v) }` means “the IR will no longer
read this value”; it does not mean “the object is destroyed at this instant.” AOT consumes it
according to its own ownership model (RC records one fewer holder; the scalar path remains a NOP);
the interpreter's `DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so this
fact has zero impact on VM corpora.

**Release-point criterion** (`plan_value_releases` in `src/middle/lower/release.rs`, issued
**before** slot allocation):

- After the value's final use within the block; and
- The value **does not live out of the block** (`v ∉ live_out[b]`)—a Phi's `incoming` is recorded in
  the predecessor's `live_out`, so it is not treated as a use within the join block;
- A value returned by `Ret` escapes with the return, cannot have an instruction inserted after the
  terminator, and receives no release when the anchor is a terminator;
- Back-edge/use-before-def (`Liveness::wrapped`) receives no whole-value release—a linear “last use”
  is not the last use on every path, and premature release is a class-D silent incorrect value.

**Conservative boundaries that explicitly receive no release**: a value with no users (dead def); a
value used only as a Phi incoming value (it is used at the predecessor exit but has no use point in
the successor block, so a safe landing point requires edge splitting); `wrapped`.

**Insertion order**: `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (insert
`Drop`, renumber the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using old-to-new flattened
indices, and rebuild blocks through `partition_blocks`) → `allocate_value_slots`. The reason for
inserting before allocation is that `Drop` is an ordinary use (`use_operands` includes `src`), so
the live intervals and the backend see the same facts. Jump targets must be renumbered after
insertion because the target is an **absolute index** in the function's flattened representation
(the coordinate contract of `partition_blocks`).

**Measured implementation results (#591 stage two)**: across 232 snapshots, `Drop vN` rose from
1,802 to 2,737 (including 899 instructions / 67 functions in multi-block functions); `locals_total`
did not change (no increase in frame slots); the corpus differential was empty at 412/412.

### Splitting `generate_call_expr_ir` (Implemented in 7d.1)

Before the split, this was a single 920-line function (746 lines at audit time; 920 lines after
moving to `middle/lower/expr/call.rs`) handling six call forms. The resulting form is:

```
generate_call_expr_ir（call.rs:479-568，函数体 78 行，只做分派）
├── 命中即返回，按序：变体构造 → 命名空间调用 → 跨文件全局槽位间接调用
│                    → 方法调用重排 → 内置容器构造 → 普通/重载调用
├── CallArgs（call.rs:31-271）——实参收集 / 命名重排 / 槽位绑定的唯一载体
│    collect_regs / bind_named_slots / collect_regs_in_slot_order / arg_expr
│    槽位判定仍唯一归 sema::inference::arg_binding::bind_args_to_params
├── emit_variant_ctor              call.rs:575-621    （RFC-010 变体构造）
├── emit_namespace_call            call.rs:631-684    （命名空间调用）
├── emit_global_slot_indirect_call call.rs:695-717    （跨文件全局槽位 → CallDyn）
├── emit_method_call_reordered     call.rs:728-853    （RFC-004 绑定重排）
├── emit_builtin_container_ctor    container.rs:175-220（RFC-011 §Vec 容器构造）
└── emit_plain_call                call.rs:864-1457   （无绑定方法 + 函数形态）
```

**Two corrections to the old draft's premises**: ① The original design assumed that “SSA has
converged `arg_regs` to one `ValueId` per argument, and the six branches only push without
reordering”—this premise does not hold in the current tree; C1 requires preserving order, so the
implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`) and gathers all of them into `CallArgs`, rather than scattering them across
branches. ② The original names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` /
`emit_method_call` do not match the six implemented names; this table is authoritative.

**Inline copies eliminated during convergence** (eliminated during the split rather than moved
verbatim): positional-argument evaluation 5→1, named-argument slot insertion 2→1, reconstruction in
slot order 2→1, and positional/named index conversion 4→1.

**Assertion of “fill with 0” in 7d.2**: the three equivalent `unwrap_or_else` branches that filled
with `Load 0` now return the existing **E3005** (`ErrorCodeDefinition::ir_internal_error`). The
carrier is `CallArgs::require_complete_slots`, not the draft's `fill_missing`; the **only retained**
zero-value construction is the empty `Pair(Int)()`—that is valid zero initialization under SPEC
§4.3, and the corpus `generic_constructor.yx` asserts `z.first == 0`.

**Criteria**: the pure relocation is C1 snapshot zero-diff + byte-for-byte equality across 412
corpus items; the assertion changes use C4 (four new direct-driver cases: red under the old
implementation, green under the new one).

### Function-Valuing of Local Lambda Bindings (#599 Implemented)

`f = (x: Int) => x + 1` is a **function-value binding**: the name's static type is
`Fn{parameters, return position}`, and the call site performs an indirect call through the function
value. The implemented form (the Assign arm in `src/middle/lower/stmt.rs` and
`src/middle/lower/expr/closure.rs`) is:

- Lambda bodies are still lifted into named functions, leaving recursive and static-call forms
  unchanged;
- The lifted function's return position takes the **tail-value type of the function body** (RFC-010a
  rule ①: the function body's value = the tail expression). Previously, unannotated lambdas always
  recorded `Void`, contradicting the `Int` `Ret` at the tail; when a consistent and determinate
  tail-value type cannot be obtained, `Void` is retained and no type is guessed;
- The binding site emits `MakeClosure` into that binding's local slot and registers
  `Fn{parameters, return position}` in `local_fn_value_types` (`src/middle/lower/mod.rs`);
- The `Var` arm of `expr_value_type` uses this fact when the sema local type has not converged, so
  the callee value of `CallDyn` has the concrete function-value type—AOT checks the parameters and
  return position item by item, and the value table does not record an unconverged type;
- The call site changes from a name-based `Call` to `CallDyn` (`is_static_fn_name` treats a local
  binding as a value).

**Boundary**: a local lambda binding with an `Fn` annotation retains a static `Call` (the return
position comes from the annotation). Some implementation headers
(`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`) have call-argument positions that differ
from the lifted function's formal-parameter positions; a static `Call` ignores the extra positions,
while converting it to a function value would change the call contract, so this is outside the scope
of this criterion.

**Criteria**: `src/middle/ir/tests/local_lambda_value.rs` directly verifies the lifted function's
return position, the `MakeClosure` landing point, and both ends of the `CallDyn` type (direct call /
passed as an argument / nested call / binding inside a lambda body); the corpus snapshot
`tests/yaoxiang/01-syntax/functions/lambdas.yx` was regenerated in the same commit, and the same
source is asserted successfully in both execution modes of the VM in
`src/middle/lower/expr/tests/closure.rs`.

### Completing Closure-Body Types for Returned Closures (#600 Implemented)

For `make: () -> ((Int) -> Int) = () => (x) => x + 1`, the returned closure previously had two type
gaps: the value type of the final expression in the closure body (`closure_0`) was explicitly
unknown (`TypeRef("?")`), and the `MakeClosure` destination in the curry wrapper layer
(`make: () -> (Int) -> Int = { (x) => x + 1 }`) was likewise unknown. AOT rejects IR with a position
in both the “closure-body value type is explicitly unknown” and “unsupported type” cases, making
`make()(2)` unable to produce usable IR. The root cause is that sema's `local_var_types` is keyed by
**name**, and inferred parameters often remain at type variables; lowering itself knows the declared
types of the parameters (annotation / return-position inner Fn / sema's lambda result type), but
does not use them for `Var` reads in the body.

The implemented form (`src/middle/lower/scope.rs`, `expr/closure.rs`, `stmt.rs`, and `curry.rs`) is:

- **In-frame parameter-slot types** (`frame_slot_types`, slot number → `MonoType`): after
  `register_local`, the parameters of all six function-body forms are registered with their declared
  types; only **real sources** (author annotation / a declared same-kind position / sema's lambda
  result type) are registered, and an `Int(64)` placeholder serves only frame layout and is not
  written to the value table. Frame boundaries are saved/restored together with `NestedBodyGuard`.
- **Upvalue capture types** (`frame_upvalue_types`, upvalue index → `MonoType`): the environment
  operands at the closure-creation site (value-table type / outer-frame parameter-slot type /
  constant / global-slot declared type) are finalized before `MakeClosure`, so `LoadUpvalue` in the
  body has a type fact; captures that cannot be typed remain explicitly unknown.
- **`Var` arm of `expr_value_type`**: sema is authoritative once converged; otherwise, the current
  frame's type ledger is queried by **binding position** (slot number / upvalue index), so same-name
  shadowing does not mix types; if that fails, the local-function value table from #599 and sema's
  unconverged type are used. If the type still cannot be obtained, it falls back to explicitly
  unknown rather than being guessed.
- **Curry-wrapper return value**: the `MakeClosure` destination type = the next layer's signature.
  The parameter table comes from `curry_layer_param_types` (derived from the same source as the next
  layer's `FunctionIR` `params`), and the return position comes from
  `MonoType::from(layer.return_type)`, so the value-table type agrees item by item with the next
  layer's actual signature, and the callee value of `CallDyn` can be checked.

**Boundary**: closures that capture outer values remain within the AOT stage-2 rejection surface
(environment pointers); this item only adds IR type facts. The **result type of calls inside a
closure body** still belongs to the sema call-site fact (#593 surface); parameters with neither an
annotation nor a declaration source (such as the free parameters of an unannotated local lambda)
still fall back to explicitly unknown, and placeholders are not treated as types.

**Criteria**: `src/middle/ir/tests/returned_closure_body.rs` directly verifies the value type of the
closure body's tail `Ret`, the function-value type of the `MakeClosure` destination, and both ends
of the `CallDyn` type (parenthesized return / curry chain / two-layer return / capturing function
parameter); `src/middle/lower/expr/tests/closure.rs` asserts consistent behavior for four forms in
both Embedded and Standard execution modes; snapshot drift (`paren_return_fn`, `curry_value_fix`,
`closure*`, `generics/*`, and `imports`, among 15 files) was regenerated in the same commit and
manually checked item by item: only explicit unknowns were replaced with types from existing
sources, and no instructions were rewritten.

### `synth.rs` Boundary: Turning Implicit Callbacks into an Explicit Synthesized-AST Boundary

**Implemented form**: `src/middle/lower/synth.rs` is the only module in L3/L4 production code
permitted to construct `ast::Expr` / `ast::Stmt` / `ast::Type`. Pattern matching, read-only queries,
and test fixtures do not count as synthesis. The current production synthesis points are spawn's
Lambda/Stmt and spawn-for's Lambda, all of which go through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field, nor is it
pretended to be consumed by an AST helper. It contains runtime environment operands and
named-capture names, which the caller explicitly passes to `generate_expr_ir_with_env` together with
the synthesized node:

```rust
pub(super) struct SynthEnv {
    pub(super) env_vars: Vec<Operand>,
    pub(super) env_names: Vec<String>,
}

pub(super) fn synth_closure(
    params: Vec<ast::Param>,
    body: ast::Block,
    span: Span,
) -> ast::Expr
```

The environment flow is as follows:

- spawn and spawn-for construct `SynthEnv` and explicitly pass it into lowering with the synthesized
  Lambda; they no longer pre-write `pending_env_vars` / `pending_env_names`. The total environment
  slot count is derived from `env_vars.len()`, and named upvalues are offset from the length of the
  anonymous prefix; consequently, spawn-for's anonymous iteration value, outer captures, and
  parameters each occupy their proper positions.
- Ordinary lambdas complete the environment using the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawns are traversed by the same collector, with
  generator variables and nested parameters excluded according to lexical scope.
- Closure bodies register `SynthEnv` as `BindingLocation::Upvalue` in the existing symbol table.
  Variable reads and namespace-shadowing queries share this lexical binding and no longer read
  `closure_captures`.
- Nested closures use `capture_operand` to read the outer upvalue first, then pass the value to the
  inner environment; an outer local slot with the same name is never mistaken for a captured value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates it to that depth on exit
  (including early return through `?`), so capture bindings do not leak into subsequent unrelated
  lowering.
- Sema's expression-body function check parameterizes the existing input with
  `body_stmts + expression_body + span`, directly calls `check_expr`, and reuses the tail
  validation; it does not synthesize a Block/Stmt/Expr. There is no reverse dependency from sema to
  middle/lower and no additional architectural exception.
- SpawnFromList shares the `env + [anonymous item]` argument layout in Embedded and Standard, and
  injects the same environment into upvalues. The anonymous iteration value is fixed at env[0],
  named captures are read after the anonymous prefix, and parameters start after the entire
  environment.
- The dual-runtime behavior test explicitly invokes main() and separately asserts the no-capture
  item value and the item-plus-outer-capture value inside a spawn-for task; the no-capture form also
  covers the regression restoration introduced by 74febd1f. IR assertions and actual execution are
  recorded separately, and zero drift across the 403 existing corpora is not presented as behavioral
  coverage of this form.

**Criteria**: the AST-synthesis boundary of the synth layer is guaranteed by code structure—L3/L4
production code constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in
`src/middle/lower/synth.rs`; pattern matching, read-only queries, and test fixtures do not count as
synthesis, and synthesis sites outside `synth.rs` are rejected by review. The original
`scripts/ci/check-synth-boundary.py` and the CI's `synth-boundary` job were deleted according to the
user's 2026-11-24 decision D, and the automated scanning gate is no longer maintained: heuristic
token scanning cannot cover arbitrary legal use / alias / re-export forms (after successive patches
it was still bypassed by `pub type` re-exports), and its maintenance cost exceeds its benefit.

Naming conventions: `SynthEnv` and `BindingLocation` are new internal types introduced in this
batch, not reuse of existing types. The former centralizes the production-side environment operands,
named entries, and slot derivation into one explicit parameter; the latter promotes the former
`SymbolEntry.local_idx` into a discriminable Local/Upvalue location. The alternative—continuing to
pass three shared fields (which cannot prevent nested overwrites or erroneous residue), or passing
only `Vec<Operand>` (which cannot represent the correspondence between the anonymous prefix and
named captures)—was rejected for correctness reasons. The new concepts are not synonymous with
existing AST or consumption-ledger concepts and require neither import aliases nor conversion
tables.

### Handling the Span-Keying Problem (the Part SSA Cannot Resolve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism one: consumption-coverage assertion (mandatory, lowest cost; superseded by a stronger
form on 2026-10-13).** 07 defines `test_release_plan_spans_consumed` (now settled by `PlanId`). This
article's original supplement proposed making it a **runtime counter** rather than merely a test;
the implemented form is stronger—a **consumption ledger (`ConsumptionLedger<K>`) + a single
settlement point (E-level `W1090`)**—with no new diagnostic code and no reliance on an internal
counter in ir_gen to attest to itself:

```rust
// Near ir_gen.rs:341
// Record how many plans typecheck handed over
self.release_plan_total = type_result.release_plan.drops.len();
// On each hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: E3xxx NLL release plan was not consumed by the IR */);
//   }
```

**Why this works**: a `drop()` instruction for a non-`ref` local is runtime-observable (it has
destructor side effects), but **“a Drop that should have occurred did not occur” may not immediately
crash under YaoXiang's current value semantics + Arc/Rc model**—which is precisely why it was
silent. The counter turns “silent” into “detectable.”

**Mechanism two: change Span keys to `DefId` or explicit plan IDs (**implemented on 2026-10-13**:
PlanId keying / implemented through this mechanism as the structural identity key `PlanId(u32)` +
mandatory consumption settlement; see [02](02-stage-contract.md) §2, “Landing Form for Cross-Layer
Contract Keys”).** The fundamental fix is to **stop using Span as a key**. `Span` is a source
location and can drift because of macro expansion, `include`, and multi-file merging. `FunctionIR`
already has a `def: Option<DefId>` field (`ir.rs:677`), demonstrating that DefId is available at the
IR layer. **Design judgment**: introduce `PlanId(u32)` for `ReleasePlan` and `overload_resolutions`,
allocated by ownership / overload resolution at production time and matched by `PlanId` when
consumed by the IR. **This belongs to 02's obligation-ledger (`Obligations`) scope and should be
implemented together with [02](02-stage-contract.md), not in this article.**

**Mechanism three: definition-order dependency in `method_def_ordinals` (an independent small item,
**implemented on 2026-11-25**).** This field was originally a `HashMap<String, usize>` whose key was
the module-unqualified `"{type_name}.{method_name}"`, assigning mixed-in `#N` names according to
definition traversal order—if typecheck's registration order differed from lowering's definition
order, the same method name would resolve to a different target. **Implemented form**: typecheck
**produces `method_def_ir_names: HashMap<PlanId, String>` once** at the same point where it
registers overload candidates (bare or mixed-in `#N` names), and passes it to IR generation through
`TypeCheckResult`. The key is the **method declaration statement's `PlanId`** (AST structural
identity, the same PlanId-keyed model)—`DefId` is not allocated until the end of lowering in
`assign_defs`, so it does not exist on the typecheck side. Lowering only reads the name by
declaration identity, and **a miss fails loudly with E3005** (there is no fallback to the bare name,
because falling back would disguise “the definition name and call name came from different sources”
as a runnable program). The mutable counter and its write sites were removed, and definition names
no longer have a second derivation entry point.

### Tracking Hard-Coded Discarded Data

`impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`) originally had three
hard-coded discards; after the 7e review, there are **two genuine losses + one false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                                                                                            |
| -------------------------- | -------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Genuine loss**: the closure upvalue slot count is zeroed across a `.42` round trip; persisted with v5 (7e.1)                                                                                                                                                                                                                                                                               |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive**: the field has no producer or consumer, and the language layer has no throw/try/catch (option A in RFC-030 once used `Throw` as the carrier but was not adopted; the proposal was deleted on 2026-12-04, and RFC-036 rejected an in-process catch boundary) ⇒ there is no “lost data”; it is a dead field, is not persisted, and **has been deleted (6753bbe, P10 S6.1)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Genuine loss**: the global table (names + types) is zeroed across a round trip; persisted with v5 (7e.3), with the carrier and function signature both using `MonoType` (7e.4)                                                                                                                                                                                                             |

**Criterion (decision .42, data fidelity): an empty table with no producer is not lost data; it is a
dead path**—the same criterion as for dead opcodes. Only a container with a producer that is not
persisted is data loss. Therefore, `2312` / `2341` were included in P7 batch e (7e); `2315` is not
persisted and, as a dead field, **was deleted with P10 S6.1 (6753bbe)**; the remaining
exception-family opcode (`THROW`) was also removed on 2026-12-04 (no producer). One version
increment covers both genuine losses (`VERSION` 4→5, `.42` version increment); `.42` is a build
artifact, and cross-version compatibility is not a goal.

**The third format distortion in the same 7e batch**: the `.42` type-number table was irreversible
and had collisions—`Int(64)` and `Float(32)` were both `9`, and `Float(64)` was read back as
`TypeRef("_")`. The number table was changed to be reversible and collision-free (7e.4), and the
writing side now rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Knock-on Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                                              |
| ------------------------------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| Add the `ValueId(u32)` type                                               | File header (`ValueId` definition)            | New (**implemented in 7b.1a**)                                                                                      |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**implemented in 7b.1a**)                                                           |
| Add the `Phi` variant to `Instruction`                                    | End of the `Instruction` enum (`Phi` variant) | **+1 variant** (**implemented in 7b.1a**; the enum now has 75 variants)                                             |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | +1 field (**implemented in 7b.1b**)                                                                                 |
| Add the `ValueInfo` struct                                                | `ValueInfo`                                   | New (**implemented in 7b.1b**)                                                                                      |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**implemented in 7b.1b**, with the same shape as the existing accessors) |

The `pub use ...ast::Type` at the file header **is not changed by this article**—it belongs to the
scope of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **converged** single
type.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                                         | Location                              | Nature                                                                                                           |
| ---------------------------------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use the “expanded into Move instructions at runtime” strategy | `127-554` (currently **66** variants) | +1 or +0 variant (see below)                                                                                     |
| Add the `Phi` arm to `opcode()`                                                                | `558`                                 | Mandatory (the `BytecodeInstr` match is exhaustive)                                                              |
| Add the `Phi` arm to `size()`                                                                  | `649`                                 | Mandatory                                                                                                        |
| Add the `Phi` arm to the decoding match in `From<BytecodeFile>`                                | `943-2350`                            | Mandatory                                                                                                        |
| Correct `upvalue_count: 0`                                                                     | `2312`                                | Addressed incidentally by this article (in-memory format; persistence requires a `VERSION` increment, see below) |

**The bytecode form of `Phi` requires a design decision**. There are two options (**design judgment:
recommend A**, for the reasons under “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded by `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the beginning of the block,
  selected according to the predecessor block index. **No new opcode is added**, and the `.42`
  format is unchanged. The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode + predecessor-index encoding, with the interpreter maintaining register
  versions on jumps. **This requires changing the `executor/` state model + the `.42` format + the
  version number.** The only benefit is size.

The decisive reason for choosing A is that changing the `.42` format triggers version-number issues
and a full compatibility discussion, **whereas A's size cost is irrelevant in interpreted
execution** (the interpreter executes Move instructions, not Phi).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*` functions distributed across `101-1558`)

| Change                                                    | Location                                                                                                                         | Nature                                                                                        |
| --------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                              | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add an arm                                                                                    |
| Translation arm for `Instruction::Phi`                    | In the dispatch match, before `Free` (533)                                                                                       | New branch, expanded into a Move sequence (option A)                                          |
| Keep the existing nine NOP-degradation sites **in place** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as nine sites**: `655-657` covers two variants, and `658-660` covers four variants |

**SSA transformation does not reduce the number of NOPs.** These nine degradations reflect
expressiveness gaps where “the IR has it, but bytecode does not”; SSA transformation does not touch
them.

#### `src/backends/interpreter/executor/`

With option A, `executor/` **requires no changes at all**—`Phi` disappears at the `translator.rs`
stage and is therefore invisible to the interpreter. **This is the second decisive reason for
choosing A.**

`BytecodeInstr::Switch` at `executor/ops/control.rs:90` has an active implementation, but **no**
`Switch` / `BrTable` / `JumpTable` variant exists in `ir.rs` (measured: zero hits for all three
names in `ir.rs`)—**this is a reverse gap**: the bytecode layer has instructions the IR layer cannot
produce. It does not affect this article, but it is recorded here because it shows that “IR →
bytecode” is not surjective.

The dispatch match in `executor/debug.rs:194` likewise requires no changes (there is no new opcode
under option A).

### Compiler Change List

**File by file and function by function.** All line numbers are the **starting points** of the
changes (verified by measurement):

| No. | File                                                                      | Location                                                                         | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `src/middle/ir/ir.rs`                                                     | `Operand` enum definition                                                        | Add/remove `Operand` variants (**implemented in 7b.1a**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 2   | `src/middle/ir/ir.rs`                                                     | End of the `Instruction` enum (`Phi` variant)                                    | Add `Instruction::Phi` (**implemented in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 3   | `src/middle/ir/ir.rs`                                                     | `FunctionBody::Code`                                                             | Add `values` (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 4   | `src/middle/ir/ir.rs`                                                     | `ValueInfo`                                                                      | Add `ValueInfo` (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 5   | `src/middle/ir/ir.rs`                                                     | `values()` / `values_mut()` accessors                                            | Add accessors (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 6   | `src/middle/ir/ir.rs`                                                     | `pub use ast::Type`                                                              | **Leave `pub use ast::Type` unchanged** (scope of [03](03-type-unification.md); recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 7   | `src/middle/core/ir_gen.rs`                                               | `884-891` `next_temp_reg`                                                        | Return `Operand::Value`, increasing monotonically without rollback (**implemented in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; add an independent `next_value` counter starting at 0 for each function body; the three statement-level reclamations only roll back `next_temp` and do not touch it)                                                                                                                                                                                              |
| 8   | `src/middle/core/ir_gen.rs`                                               | `1954-1959`                                                                      | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 9   | `src/middle/core/ir_gen.rs`                                               | `3632-3638`                                                                      | **Delete** statement-level reclamation (including the `result_reg.is_none()` guard)                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 10  | `src/middle/core/ir_gen.rs`                                               | `4737-4742`                                                                      | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 11  | `src/middle/core/ir_gen.rs`                                               | `1745-1759` / `1819-1822`                                                        | Replace with an RAII guard (`generate_method_ir`, entry at `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 12  | `src/middle/core/ir_gen.rs`                                               | `1858-1866` / `2026-2029`                                                        | Replace with an RAII guard (`generate_function_ir`, entry at `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 13  | `src/middle/core/ir_gen.rs`                                               | `2116` / `2180`                                                                  | Replace with an RAII guard (`generate_curry_innermost_func`, entry at `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 14  | `src/middle/core/ir_gen.rs`                                               | `2224-2229` / `2284-2288`                                                        | Replace with an RAII guard (`generate_curry_function_ir`, entry at `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 15  | `src/middle/core/ir_gen.rs`                                               | `2768-2777` / `2820-2851`                                                        | Replace with an RAII guard (`generate_anon_binding_ir`, entry at `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 16  | `src/middle/core/ir_gen.rs`                                               | `4686-4695` / `4767-4774`                                                        | Replace with an RAII guard (`generate_lambda_body_ir`, entry at `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 17  | `src/middle/core/ir_gen.rs`                                               | `1987-2000`                                                                      | Extract the E3014 check into `check_register_budget()`, shared after the semantics are unified at `1798`/`2001`                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 18  | `src/middle/core/ir_gen.rs`                                               | `1798`                                                                           | Change `take_cur_locals(param_types.len())` to `take_cur_locals(self.temp_high_water)`, eliminating inconsistent semantics                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 19  | `src/middle/core/ir_gen.rs`                                               | `248-249`                                                                        | Delete the comment-only contract (now enforced by the type system) and replace it with an explanation pointing to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 20  | `src/middle/lower/loops.rs`                                               | `generate_spawn_for_ir`                                                          | Change to call `synth::synth_closure` (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 21  | `src/middle/lower/expr/spawn.rs`                                          | `generate_spawn_expr_ir`                                                         | Change to call `synth::synth_closure` and remove the writes/clears of shared pending fields (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 22  | `src/middle/lower/expr/closure.rs`                                        | `generate_lambda_expr_ir`                                                        | Read `SynthEnv` from the arguments instead of `mem::take`-ing shared fields (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 23  | `src/middle/lower/{mod,scope}.rs`                                         | Symbol table and `NestedBodyGuard`                                               | Remove the `closure_captures` field; replace it with `BindingLocation::Upvalue` lexical binding and depth-based restoration (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                             |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`                  | Variable and namespace queries                                                   | Change `closure_captures.contains_key` to query lexical upvalues, and unify capture materialization through `capture_operand` (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                           |
| 25  | `src/middle/core/ir_gen.rs` (audit-time path)                             | `341` + `1942`                                                                   | ~~Add a span-keyed consumption counter~~ → covered by 4.5's `PlanId` consumption ledger (the read and accounting occur together, with settlement through W1090); 7c.2 verified zero triggers, with no code changes                                                                                                                                                                                                                                                                                                                                |
| 26  | `src/middle/lower/{mod,stmt}.rs`, semantic side `sema/{checker,types}.rs` | `generate_method_ir`'s definition name + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**implemented in 7c.3**: typecheck produces mixed-in names by declaration `PlanId`, and lowering only reads them)                                                                                                                                                                                                                                                                                                                                                                                           |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                          | Audit-time `ir_gen.rs:7269-8014`                                                 | Split into `CallArgs` + six `emit_*` functions (**implemented in 7d.1**: `eb13cac`; the main function at `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                                       |
| 28  | `src/middle/lower/expr/call.rs`                                           | Audit-time `ir_gen.rs:7838-7846`                                                 | Change the “fill with 0” fallback to return the existing `E3005` (**implemented in 7d.2**: `e246d6d`; valid zero-value construction is retained)                                                                                                                                                                                                                                                                                                                                                                                                  |
| 29  | `src/middle/lower/synth.rs`                                               | **New**                                                                          | Synthesized-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 30  | `src/middle/ir/verify.rs`                                                 | **New** (the first layer of [07](07-equivalence-oracle.md))                      | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 31  | `src/middle/passes/codegen/translator.rs`                                 | Dispatch match                                                                   | Translation of `Instruction::Phi` (**implemented in 7b.3**: option A is expanded at **block entry**—`plan_phi_edges` / `emit_phi_prologue` emit `Move` groups by predecessor, existing `JMP`s between groups are skipped, and incoming-edge jumps are redirected to the group start using `(predecessor, join block's first instruction)`; the `Phi` arm in `translate_instruction` is reduced to an unreachable E8001 defensive arm—a single return position cannot hold multiple Moves distributed by predecessor, so reaching it fails loudly) |
| 32  | `src/middle/passes/codegen/operand.rs`                                    | `36-45` / `72-77`                                                                | Add the `Operand::Value` resolution arm; remove the `Temp` arm (`39-45`) (**implemented in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; no mapping reports E3017 with the instruction span); removal of the `Temp` arm was performed first in 7b.1a)                                                                                                                                                                                                                                     |
| 33  | `src/middle/core/bytecode.rs`                                             | `127-554`                                                                        | **Unchanged under option A** (`Phi` does not enter bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 34  | `src/middle/core/bytecode.rs`                                             | `558` / `649` / `943-2350`                                                       | **Unchanged under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 35  | `src/middle/core/bytecode.rs`                                             | `2312`                                                                           | Correct `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 36  | `src/backends/interpreter/executor/**`                                    | —                                                                                | **Zero changes under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 37  | `src/middle/lower/regalloc.rs`                                            | **New**                                                                          | Linear-scan allocator (**implemented in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` only handles intervals and slots, obtaining liveness facts from `liveness.rs`; returns `value_slots` and `frame_slots = named_base + max_live`; an out-of-bounds `Budget` result is reported as E3014 by `finalize_code_body`)                                                                                                                                                                                                  |
| 38  | `scripts/ci/check-synth-boundary.py`                                      | **Canceled**                                                                     | The boundary sentinel script was canceled by the user's 2026-11-24 decision D; no replacement is created                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 39  | `src/middle/lower/liveness.rs`                                            | **New**                                                                          | Sole implementation of block layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                                        |
| 40  | `src/middle/lower/release.rs`                                             | **New**                                                                          | Value-release facts (#591): CFG liveness criterion, insertion, and jump-target renumbering; stage one covers the straight-line subset, and stage two extends it to the CFG                                                                                                                                                                                                                                                                                                                                                                        |

### Backward Compatibility: Version Number for the `.42` Format

**Verified facts**: the on-disk `.42` format **already has a version-number
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` ("YXBC") and
`VERSION: u32 = 4`, writes them to the header (`:342-343`), and validates them when reading
(`:454-467`, reporting "unsupported bytecode version" if they do not match).

**Design judgment (a direct consequence of option A)**:

- `Phi` is expanded by `translator.rs` into a sequence of `Move` instructions and **produces no new
  opcode**.
- The 83 constants in `opcode.rs` **do not change**, `opcode_name()` (`120`) is unchanged, and the
  decoding match (`bytecode.rs:943-2350`) is unchanged.
- The field layout of the `.42` format **does not change**, and `VERSION` remains 4. Old `.42` files
  can still be read by the new binary, and new `.42` files can still be read by the old binary.
  **SSA transformation itself does not require a version increment.**

**The only scenario requiring a version increment is the correction of `2312 upvalue_count`**
(decision: increment the `.42` version and handle it together with the version bump): add an
`upvalue_count` field to `BytecodeFunction` and have the encoder write it, which is **a new field in
the format**, and increment `VERSION` from 4 to 5. The existing version check on the reading side
rejects old files according to existing behavior—`.42` is a build artifact (`main.rs:671`),
cross-version read compatibility is not a goal, and the version increment requires no additional
migration mechanism. Already allocated but unused opcode values (the dead opcode path, and `Switch`
/ `TailCall` deleted from the dead paths) are reclaimed together with the version increment.

## Implementation Essentials

### Batched Strategy

Implement in four batches. **Every item within a batch has an independent commit, independent
criterion, and independent revert**. In the table below, “change item” refers to the corresponding
number in “Compiler Change List”.

| Batch       | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Change items                 | Criterion                                                                                                                                                                    | Rollback point                                                                                                                                                 |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batch a** | Eliminate multiple definitions: delete the three statement-level reclamations → replace six save/restore sites with RAII guards → unify semantics                                                                                                                                                                                                                                                                                                                                                                                                          | 8–10 (first) → 11–16 → 17–18 | Deleting the reclamations: **C4** (behavioral equivalence + first-layer dominance invariants). RAII and semantic unification are pure relocations: **C1** snapshot zero-diff | One commit per item; `git revert` rolls it back                                                                                                                |
| **Batch b** | Switch to the SSA form: structural changes to `ir.rs` + mechanically change temporary-value production to `Operand::Value` → add the `Phi` arm to `translator.rs` (option A) → add the linear-scan allocator. Within the batch: converge the `Operand` variants + introduce the `Instruction::Phi` variant → add `FunctionIR` / `BasicBlock` / type-annotation fields → change `next_temp_reg` to produce `Operand::Value` → add the `Phi` arm to `translator.rs` + populate `BasicBlock.successors` → add the linear-scan allocator, in that serial order | 1–5, 7 → 31–32 → 37          | **C4**: behavioral equivalence + all-green `verify_ssa` + `.42` round-trip tests                                                                                             | Changes to `ir.rs` **occupy one commit by themselves** (the type change affects compilation throughout the repository and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code changes) → make `method_def_ordinals` read-only (the sentinel script was canceled by the user's 2026-11-24 decision D)                                                                                                                                                                                                                                                                                                                             | 20–24, 29 → 25 → 26          | **C4**: behavioral equivalence; the consumption counter must have zero triggers on the new diagnostic (otherwise, a real mismatch exists)                                    | Independent commit                                                                                                                                             |
| **Batch d** | Split `generate_call_expr_ir` + assert the “fill with 0” fallback (**implemented**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                        | 27–28                        | Pure relocation: **C1** snapshot zero-diff. Assertion changes: **C4** corpus differential + first-layer verifier                                                             | Independent commit                                                                                                                                             |

**Three dependencies whose order within the batches cannot be exchanged**:

1. Batch a's “delete reclamations” comes after batch b's `ir.rs` changes (deletion of the three
   statement-level reclamations landed with 7b.4 and the linear-scan allocator in the same batch,
   with 7a.1 executed together)—first make `next_temp` monotonically increasing; only then does
   `ValueId` have the semantic basis for “single definition” (this semantics becomes established
   after 7b.2 changes `next_temp_reg` to produce `Value` and 7b.3 implements the `Phi` arm).
2. Batch b's `Phi` arm must precede batch d's split—otherwise the split would carry the old
   `arg_regs` ordering assumptions into the new file unchanged.
3. Batch d must come last—it depends on the previous two batches having converged `arg_regs`
   semantics to “one independent `ValueId` per argument.”

**Position relative to RFC-039**: all four batches fall within **P7** of RFC-039, and the criterion
tiers (`verify_loose` / `verify_ssa`) are established by P2. The batches are **serial** with one
another, but items 8–10 / 11–16 / 17–18 within batch a have only ordering constraints and no
coupling.

### Hard Prerequisites

**Prerequisite one: criterion baseline.** The first-layer verifier's `verify_loose` mode in
[07](07-equivalence-oracle.md) **must first run green on the existing (non-SSA) IR** before batch a
may begin.

Reason: SSA transformation uses C4 as its criterion (behavioral equivalence + invariants). If the
invariant verifier itself cannot run green on the pre-change IR, every acceptance step in batches
a–d lacks an executable criterion and can rely only on corpus differentials—yet corpus differentials
are **precisely insensitive** to defect classes 1/2/3 (as demonstrated by “Alternative A” in 07).
**This is a genuine ordering constraint.**

**Prerequisite two: convergence of type representations.** [03](03-type-unification.md) must
complete the convergence of `pub use ast::Type` at `ir.rs:3` and remove the
`From<MonoType> for IrType` bridge at `bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` would
introduce a third set of type-compatibility checks.**

### Rollback Strategy

- Each change is an independent commit, and the `git revert` granularity equals the change-item
  granularity.
- The structural changes to `ir.rs` in batch b are **the only part that cannot be rolled back
  incrementally** (type changes affect compilation throughout the repository). Therefore, they must
  **occupy one commit by themselves**, and batch a must already have run green and have a revertible
  baseline before that commit.
- **Do not use a feature flag.** Reason: additions and removals of `Operand` variants cannot be
  isolated with a runtime switch; a feature flag would cause CI to stop testing the other path
  indefinitely—reproducing the “test wiring depends on human memory, and corruption silently occurs”
  issue recorded in RFC-039.

### Expectation Management: Net Increase of 900–1,600 Lines

**This must be stated up front; otherwise, implementation will be interrupted by questions about why
“the line count did not decrease.”**

| Item                                      | Line-count change                                                                                                                                                           |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Starting point                            | `ir_gen.rs` **8,448**                                                                                                                                                       |
| Delete three statement-level reclamations | **−15**                                                                                                                                                                     |
| Replace six save/restore sites with RAII  | Net ±0 (the RAII guard definition adds about 20 lines, while the use sites decrease from 22 lines to about 12)                                                              |
| Modify `next_temp_reg`                    | +5                                                                                                                                                                          |
| Split `generate_call_expr_ir`             | **+40–80** (the overhead of six `emit_*` signatures and parameter passing; this is the typical cost of a pure relocation split, and **splitting increases the line count**) |
| Span-keyed consumption counter            | +15                                                                                                                                                                         |
| Make `method_def_ordinals` read-only      | +20                                                                                                                                                                         |
| New `synth.rs` file                       | +80–120                                                                                                                                                                     |
| New `verify.rs` file                      | +400–600 (the first layer of 07, although within this article's scope it is counted separately)                                                                             |
| New `regalloc.rs` file                    | **+500–1,000** (measured at 271 lines in 7b.4)                                                                                                                              |
| **Total**                                 | **`ir_gen.rs` grows from about 8,448 to 8,600–8,800; including new files, the net increase is 900–1,600 lines**                                                             |

**The early expectation that “8,448 will become 5,000–6,000” was wrong**; the measured extrapolation
produced the opposite result. The reasons are:

1. **The core benefit of this article is not reducing the line count; it is eliminating an entire
   class of defects that “fail without reporting an error.”** The six manual save/restore sites (22
   lines) become about 12 lines plus a guard type after SSA + RAII—**the line count is almost
   unchanged, but “forgot to restore” changes from a possibility into a compile error**.
2. **A pure relocation split necessarily increases the line count.** The 746-line
   `generate_call_expr_ir` is split into seven functions, each of which must repeat the signature
   (the function already has `#[allow(clippy::too_many_arguments)]`, `7268`), the `&mut self`
   binding, and error propagation. **“Splitting the file to reduce the line count” is a
   misunderstanding—it reduces cognitive load, not physical lines.**
3. **The new verifier and allocator are net additions.** These two additions (about 900–1,600 lines)
   are precisely **the carriers of the benefit**.

**An honest statement of the net benefit**:

> In terms of lines, this article will most likely produce a **net increase**. The benefit lies in
> **verifiability**—turning defects that “fail without reporting an error” into invariants that
> “fail the build with an error.” If line count is used as an acceptance criterion, this article
> will fail; the correct acceptance criteria are those in the “Batched Strategy” section.

**This stage intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see prohibition two in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is needed**—the justification for the increase is the
separation-of-concerns argument: SSA transformation extracts “register allocation + definition
discipline” from lowering into independent modules, and the increase in code buys the elimination of
the two classes of manual discipline involving “misalignment without an error, only an incorrect
value”: the six manual save/restore sites and the semantic reordering of `arg_regs`.

## Key Decisions and Rationale

### Three Core Decisions

**Decision one: temporary-value strategy—delete the three statement-level rollbacks so that single
definition becomes a mathematical consequence of construction.** The current rollbacks (`1954-1959`
/ `3632-3638` / `4737-4742`) exist to reuse temporary slots. Deleting them makes `next_temp`
monotonically increasing, and every temporary slot naturally has exactly one definition point.
**Hand-copied differences of this kind**, such as the guard at `3632` having `result_reg.is_none()`
while the other two do not, disappear along with the rest. The cost is increased slot
occupancy—`temp_high_water` already has a 255-limit check (`1992-2000`) as a backstop.

**Decision two: do not perform mem2reg; perform explicit renaming only.** The reasons are given
under “Value Identification Scheme”: YaoXiang's `&` / reference / ownership semantics make “which
slots can be promoted to memory” a type-system problem that requires the converged type
representation from [03](03-type-unification.md). **Performing mem2reg before 03 is guessing.**
Explicit renaming only requires changing the return-value semantics of `next_temp_reg` in one place
and deleting the three rollbacks; it does not touch the control flow of any lowering algorithm.

**Decision three: use option A for `Phi` (an IR-only pseudo-instruction expanded into a sequence of
Move instructions).** `executor/` and the `.42` format have **zero changes**, confining the
regression surface to L3. The decisive reason is that changing the `.42` format triggers
version-number issues and a full compatibility discussion, whereas A's size cost is irrelevant under
interpretation (Move instructions are executed, not Phi). The cost is that `Phi` is invisible in
`dump_bytecode` (when entering the C1/C2 stages, note that the third layer in 07 compares it).

### Rejected Alternatives

**A. Split everything at once (simultaneously perform SSA + splitting + the `synth` boundary + the
allocator). Rejected.** This violates 07's core principle: criteria must be tiered by category.
Mixing four batches into one PR mixes pure-relocation changes with C4 changes, making snapshot drift
impossible to attribute—once a snapshot changes, it is impossible to tell whether the split
relocated something incorrectly or SSA changed it incorrectly. **Rollback granularity degrades from
“change item” to “everything.”**

**B. Split the file first, then optimize ordering. Rejected.** Splitting does not eliminate any root
cause: the six manual save/restore sites remain scattered across 10 files, and the semantic
reordering of `arg_regs` still requires manual reasoning. Worse, **splitting first loses the
opportunity to “establish criteria before making changes”**—the split produces a large line-level
diff that mixes into the diffs of subsequent SSA changes, invalidating review. This has the same
root cause as the eight orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78
tests that never ran): **if the order is wrong, every subsequent step accelerates along an incorrect
foundation.**

**C. Introduce an intermediate SSA layer without changing the existing lowering. Rejected, but
recorded as “a third path once considered.”** The form would leave `ir_gen.rs` unchanged and add a
pass that converts its non-SSA IR into SSA IR. Its **advantage** is that lowering is completely
untouched and rollback is easy. **Reasons for rejection**: (1) It does not eliminate the root cause
of defect class 1—the three statement-level reclamations remain in `ir_gen.rs`, and the six
save/restore sites remain separated by 59–161 lines. A conversion pass can merge multiple
definitions into `Phi`, but **it cannot fix “an inner function's name leaks into the outer
function”**—that is a `cur_locals` save/restore error that occurs before the IR form and is
therefore invisible to a conversion pass. (2) It makes SSA a second representation—the repository
already bears witness to three parallel type representations, and this project's core lesson is that
**“boundaries exist only in people's awareness.”** (3) `verify_loose` becomes a permanent burden.

**D. Keep the status quo and only add a verifier. Rejected as the sole solution, but it is a
component of this article.** Alternative B in RFC-039 reaches the same judgment: a gate can prevent
regression, but cannot repair the status quo. **However, what D can accomplish must be stated
clearly**: D can **catch instances** of defect classes 1/2/3 (provided that the verifier covers
dominance, type consistency, and inner isolation), but it cannot catch defect class 4
(`closure_captures` leakage), which requires a cross-function liveness assertion beyond the function
boundary of `verify(&ModuleIR)`. **Therefore, D is not an alternative to this article; it is a
prerequisite.**

## Known Limitations and Risks

### Risks

- **Net code increase of 900–1,600 lines** (new `verify.rs` / `regalloc.rs`). **This is not a risk
  point**—the 2026-10-03 decision canceled line-count / size gates, and scale is addressed through
  separation of concerns (see prohibition two in [08](08-maintenance-mechanism.md)). The increase is
  justified by replacing the two classes of manual discipline involving “misalignment without an
  error, only an incorrect value”: the six manual save/restore sites and the semantic reordering of
  `arg_regs`.
- **The “single definition” check in `verify.rs` is meaningless in the non-SSA form**
  (`Operand::Local` permits multiple definitions)—07 records this limitation, and `verify_loose` is
  its degraded mode for this batch.
- **Deleting statement-level reclamations changes the temporary-slot allocation pattern**
  (implemented in 7b.4, with 7a.1 in the same batch): after deleting the reclamations, slots are
  reused by the linear-scan allocator according to live intervals, so **the allocation result
  changes**—this is precisely why C4 must genuinely run across the full corpus; the measured
  differential is empty at 403/403.
- **`u8` / 255 slot limit**: the two corpora that exceeded the limit after the reclamations were
  deleted (`string_ops.yx` with 354 monotonic slots, `list_comp.yx` with 323 monotonic slots) were
  compressed by the allocator to **15 / 24 frame slots**; the budget gate now reports E3014 only
  when the frame genuinely cannot fit after allocation (carrying the function-body declaration
  span), rather than incorrectly rejecting based on the “cumulative temporary count.”
- **The advantage must also be recorded**: turning “errors that cannot be tested” into “invariants
  that can be tested”; no backend changes (`executor/` and `.42` have zero changes); no changes to
  the semantics of `Instruction` (all 76 → 77 variants are retained, and all 50 `translate_*`
  functions are retained); incremental implementation is possible (each item has an independent
  revert).

>

## See Also

### Documentation

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — overarching
  framework; four-layer model, criterion tiers, and P1–P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard prerequisite**; definition of the C4
  criteria, `verify_loose` / `verify_ssa`, three-layer criteria, and the limitation that snapshots
  are immune to `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard prerequisite**; convergence of three
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — `Obligations` ledger; ownership of the
  `ReleasePlan` `PlanId` transformation
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — eight orphan test trees; the counterexample
  to “create the directory first and fail to wire it up later”

### Code Locations

**IR definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` (scope of [03](03-type-unification.md))
- `src/middle/core/ir.rs:12-20` — 7 `Operand` variants
- `src/middle/core/ir.rs:47-533` — 76 `Instruction` variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (feasibility basis for the `PlanId`
  scheme)
- `src/middle/core/ir.rs:689-719` — accessors such as `all_instructions`

**Defect class 1 (multiple definitions and save/restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for the seven nested-function-body
  entry points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — sole table-extraction + E3014 budget point
  (`MAX_REGISTERS = 255`), combining block splitting / slot allocation / table extraction
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only from within `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (sole production point for `value_slots`
  and `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level reclamations
  removed (7b.4); slots are now reused by the allocator
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — the target of the “jump target exists”
  invariant in 07

**Defect class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  a clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill with 0” fallback

**Defect class 3 (span keying)** — the following are **audit-time** evidence pointers (after the 4.5
key migration: the `release_plan` / `overload_resolutions` keys have been converted to `PlanId`, and
current-state pointers are in [02](02-stage-contract.md) §2, “Landing Form for Cross-Layer Contract
Keys”; `method_def_ordinals` was eliminated by 7c.3 through mechanism three)

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of the three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write site of
  `method_def_ordinals` (key is the module-unqualified `"Type.method"`; **the field was deleted in
  7c.3**, and this is audit-time evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — the two fields in the propagation structures
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — `ReleasePlan`
  definition and production
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer propagation
- `src/frontend/core/typecheck/inference/expressions.rs:4366` / `statements.rs:2758` / `2857` —
  production of `overload_resolutions`

**Defect class 4 (implicit ordering dependency)**

- `src/middle/core/ir_gen.rs:4143` / `4245-4256` — AST synthesis and callback in
  `generate_spawn_for_ir`
- `src/middle/core/ir_gen.rs:6641` / `6698-6714` — the equivalent handshake in
  `generate_spawn_expr_ir`
- `src/middle/core/ir_gen.rs:6543` / `6571-6572` / `6589-6593` / `6600` — `pending_env_*` and
  `closure_captures`
- `src/middle/core/ir_gen.rs:6284` / **`458`** — the two read sites of `closure_captures`
- `src/middle/core/ir_gen.rs:510` / `1266` / `1399` — three other `ast::Type` construction sites

**Downstream**

- `src/middle/core/bytecode.rs:127-554` — 66 `BytecodeInstr` variants
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule` (1,408
  lines)
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hard-coded discards (compare `2344` /
  `2347`); old audit records, with review conclusions under “Tracking Hard-Coded Discarded Data”
  (two genuine losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (the bridge awaiting removal
  in [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — nine NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` upper
  limit of 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; the file contains 83 constants
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current test status**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]` blocks, 0 `mod tests` modules
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, with 29 tests
  in total; `def_assign` / `local_slots` positively pin down DefId and slot naming, with no IR
  structural-invariant validation
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — four references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the last test in the file; the file contains 1,209 lines
  / 23 `#[test]` functions)

**Engineering configuration**

- `Cargo.toml:37-39` — dev-dependencies are only `criterion` / `proptest`; `[dependencies]` contains
  no regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans the `/rfc/draft`
  directory; this article is not in that directory and is referenced by RFC-039 and this directory's
  index

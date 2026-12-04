# SSA Conversion of the Intermediate Representation

> **Companion design document.** This article is a companion to
> [RFC-039 Compiler Architecture Restructuring](../../rfc/accepted/039-compiler-architecture.md).
> The four-layer model, acceptance-criteria tiers, and execution-phase order are defined in the main
> body of RFC-039; the positioning of each companion document is described in the
> [index for this directory](index.md).

## Positioning and Scope

This article addresses the IR construction discipline of the L3 layer. It proposes a construction
model with “one definition per value” for `src/middle/core/ir_gen.rs` (8,448 lines). **The goal is
not to introduce a new instruction set, but to eliminate three classes of discipline defects that
produce no error when they fail**:

1. Six manually managed register save/restore pairs separated by dozens of lines;
2. Semantic reordering of `arg_regs` shared by six branches inside `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This article is responsible for: changes to the IR shape (`Operand` / `Instruction`),
temporary-value allocation discipline, explicit cross-layer contracts, decomposition of
call-expression dispatch, and integration of the IR static verifier.

This article is not responsible for: convergence of type representations
([03](03-type-unification.md)), phase contracts and the obligation ledger
([02](02-stage-contract.md)), definition of equivalence criteria and gating
([07](07-equivalence-oracle.md)), frontend paradigms ([05](05-frontend-paradigm.md)), or cleanup of
dead-code and speculative designs ([06](06-cleanup-inventory.md)). This article repeatedly cites
conclusions from those documents without re-arguing them.

**Criteria category** follows **C4 (IR shape changes)** from
[07 Equivalence Criteria](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, without requiring byte-for-byte equality of IR snapshots. SSA conversion necessarily
changes the IR shape; forcing snapshot equality would encourage the team to weaken the criteria—the
exact trap recorded in 07.

**Its position in the RFC-039 phase sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, with acceptance defined as behavioral equivalence + a green `verify_ssa`). The
implementation batch numbers within this article (batches a–d) are separate from the ordering within
P7: the former are this article’s batch strategy, while the latter are RFC-039’s global phases.

## Feasibility Preconditions

**Verified facts.** The IR already has **all structural preconditions required to construct SSA**:

| SSA precondition                | Current repository state                                                                                         | Location                                                        |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Explicit CFG                    | `BasicBlock { label, instructions, successors }`                                                                 | `BasicBlock` in `src/middle/ir/ir.rs`                           |
| Explicit entry block            | `FunctionBody::Code { blocks, entry, locals }`                                                                   | `FunctionBody` in `src/middle/ir/ir.rs`                         |
| Scope-nesting information       | `LocalSlot::scope_depth` (“0 = function parameter layer, used to disambiguate duplicate names in nested scopes”) | `LocalSlot` in `src/middle/ir/ir.rs`                            |
| Three-address form              | 76 variants, 54 with `dst: Operand`, and 3 with `dst: Option<Operand>`                                           | `Instruction` in `src/middle/ir/ir.rs`                          |
| Per-instruction span            | Every variant has a `span: Span` field                                                                           | Same as above                                                   |
| Value types can be annotated    | `LocalSlot::ty: MonoType`                                                                                        | `LocalSlot` in `src/middle/ir/ir.rs`                            |
| Upper-bound check on slot count | Single point for table retrieval and the E3014 budget gate (`MAX_REGISTERS = 255`)                               | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4) |

**If these preconditions were absent, the cost estimates in this article would be completely
different.**

**The two decisive points:**

**First, SSA conversion does not add a capability; it removes a capability dependency.** In the
current implementation, temporary slots are **deliberately designed to be defined multiple
times**—`generate_function_ir` and `generate_block_ir` in `src/middle/lower/stmt.rs`, and
`generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs`, explicitly roll `next_temp` back in
three places. The first step in SSA conversion is to **delete these three rollbacks**, making
`next_temp` monotonically increasing. Once they are deleted, **every temporary slot naturally has
exactly one definition point**—single definition changes from “a rule that must be checked” into “a
mathematical consequence of the construction model.” Batch a only converged the save/restore surface
(see “Defect Class 1”); the three rollbacks were deleted with 7b.4 in batch b, when the allocator
took over slot reuse (2026-11-22).

**Second, the upper bound on slot count is a hard check, and deleting the rollbacks briefly caused
the slot count to become unbounded (resolved in 7b.4).** The budget gate in
`src/middle/lower/scope.rs` reports E3014 when the count exceeds 255. After deleting the three
reclamation sites and running the full corpus, two corpus cases crossed the limit and triggered
E3014: `src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; the peak slot count in the
remaining corpus rose from 51 to 211. **After 7b.4 landed:** the linear-scan allocator reuses slots
according to live intervals, and the two corpus cases now use **15 / 24 frame slots** (344 / 304
values); the remaining 403/403 corpus cases are behaviorally equivalent. E3014 henceforth means only
“frame slots after allocation >255”.

**The combined meaning of these two points**: lowering already maintains all bookkeeping information
required by SSA, but merely **reclaims** it; 7b.4 makes the allocator responsible for slot reuse and
removes the reclamation. The main SSA work lies in decomposing `generate_call_expr_ir` and making
cross-layer contracts explicit, not in building IR expressive power.

### Prerequisite: Unification of Type Representations

**Verified facts.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`, and `LocalSlot::ty`
(`ir.rs:656`) uses `MonoType`. The third representation is `ir::Type` on the serialization side,
bridged by `impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **two type representations coexist in the IR, and one of them directly `pub use`s
the AST type.**

SSA conversion requires a new `Phi` variant and a recorded type for every SSA value (for the
verifier’s “type consistency” invariant), as well as a determination of whether the types of two
predecessors at a CFG merge point are compatible. **If type representations have not converged, SSA
will require a separate type-compatibility implementation for every representation**—and the third
representation will grow accordingly.

This is not a question of which should be done first; it is a question of **which order would
produce three type-compatibility implementations**.
[03 Type Representation Unification](03-type-unification.md) must first complete the convergence of
`pub use ast::Type` at `ir.rs:3` and the removal of the bridge at `bytecode.rs:2353`. Item 6 of the
modification list explicitly records that `ir.rs:3` **is not changed by this article**.

## Current State: Four Classes of Defects

`ir_gen.rs` is not “an ugly file that happens to work.” It is a file that **bets correctness on
careful line-by-line human review**:

- The file contains **0 `#[cfg(test)]` and 0 `mod tests`** (measured).
- `src/middle/core/tests/mod.rs` declares three modules: `bytecode`, `def_assign`, and
  `local_slots`, with 29 tests in total. `def_assign.rs` and `local_slots.rs` **positively** cover
  ir_gen’s DefId allocation and local-slot naming (sentinel-level coverage), while all four
  references to ir_gen in `bytecode.rs` (`421` / `423` / `1028` / `1173`) are **negative
  assertions**—“ir_gen does not produce”, “ir_gen also does not construct”, and “the ir_gen frontend
  does not construct the corresponding IR”.

In other words: ir_gen has 29 sentinel-level tests pinning local behavior, but **has no IR
structural-invariant validation** (dominance, single definition, jump targets, type
consistency)—none of the three modules declared by `middle/core/tests/mod.rs` positively asserts the
overall IR shape.

This file also happens to contain several classes of defects that **compile successfully, pass all
checks, and let the program run normally while producing incorrect values**. Their common property
is: **failure produces no error**.

This is where the highest risk lies. The problem is not “the function is too long” or “the naming is
confusing”; it is that **there is no machine-executable enforcement mechanism for the file’s core
invariants**.

The contract “save state before generating a nested function body and restore it afterward, or inner
function names will leak into the outer scope” is enforced by the type system: `NestedBodyGuard` in
`src/middle/lower/scope.rs` exclusively owns `&mut` access to the generator, and frame capture and
restoration each have exactly one implementation (see “Defect Class 1”).

**Why simply “adding a verifier” is insufficient**: a verifier can **catch** these defects, but it
cannot catch their **causes**. The cause is not “a reviewer missed something,” but:

> **The current IR shape itself permits a slot to be defined multiple times, and ir_gen’s
> temporary-register allocator deliberately depends on this property.**

The concrete evidence is three statement-level register reclamations (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`). At the end of every statement, they roll `next_temp` **back**
to the greater of “the last named slot” and `temp_floor`
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot is **written repeatedly** within one function body, and both the number and
order of writes and the live intervals are completely determined by a single manual decision: when
to roll back.

Under this shape, “single definition” is not a rule that can be introduced incrementally; it
**directly conflicts with the register-allocation strategy**. Therefore, SSA conversion is not
adding a check to existing code; it is **replacing the allocation strategy that depends on multiple
definitions**. The good news is that replacing this strategy is inexpensive—see “Feasibility
Preconditions” above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (the Three Reclamations Were Deleted in 7b.4)

**Verified facts.** There are seven entry points that require save/restore when entering a nested
function body. Batch a (7a.2) converged them into one RAII guard: `NestedBodyGuard<'a>` in
`src/middle/lower/scope.rs` (`Deref`/`DerefMut` to the generator, with unconditional restoration in
`Drop` and `#[must_use]`).

| Entry function                       | File                               | Guard form                    | Restoration scope                                       |
| ------------------------------------ | ---------------------------------- | ----------------------------- | ------------------------------------------------------- |
| `generate_method_ir`                 | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Slot table + span (the three counters are not restored) |
| `generate_function_ir`               | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Same as above                                           |
| Nested function definition call site | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter`      | Slot table + span + three counters                      |
| `generate_lambda_body_ir`            | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_anon_binding_ir`           | `src/middle/lower/globals.rs`      | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_curry_innermost_func`      | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_curry_function_ir`         | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                           |

- Frame capture occurs only in the two constructors (`enter` / `enter_decl`), and restoration occurs
  only in `Drop`; the guard exclusively owns `&mut` access to the generator for its lifetime, so no
  second `&mut` is available in scope. All `?`/early-return paths restore state through `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`; from 7b.4 onward,
  `next_temp_reg` maintains only the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was deleted with the three reclamations).
- `enter_decl` does not restore the three counters: after a function or method body returns to the
  module-initialization flow, subsequent definitions continue from the child body’s final value
  number. This is the constraint for zero drift in C1 snapshots and the interpretation that “the
  declaration surface restores only the table”.

**Unified interpretation and a single budget point (from 7b.4)**: `finalize_code_body` in
`src/middle/lower/scope.rs` is the only table-retrieval and budget point. It retrieves the table
according to `frame_slots = named_base + max_live`, reports E3014 with the function-body span if the
limit is exceeded, and is the only definition of `MAX_REGISTERS = 255` in the repository. All six
function-body shapes (function / method / lambda / anonymous binding / middle curry layer /
innermost curry layer) are finalized through it, so there is no second interpretation of “how many
slots a function body should have”.

**The three statement-level reclamations were deleted (landed with 7b.4 in 7a.1, 2026-11-22)**: the
reclamation had been copied manually into `generate_function_ir` / `generate_block_ir` (with a
`result_reg.is_none()` guard) / `generate_lambda_body_ir`; after the allocator took over slot reuse,
reclamation degenerated into an identity operation, so the guards, `temp_floor` /
`saved_temp_floor`, and the loop entry/exit bookkeeping in `loops.rs` were deleted as well. Module
init / top-level statements still use the old monotonic-slot path with `value_mode=false` (the
allocator does not run); their slot numbers / table lengths shift with the number of named slots in
the function body (three snapshots measured; behavioral equivalence is covered by 403/403).

**Consequences (current shape)**: the guard exclusively owns `&mut`, restoration has only one
implementation in `Drop`, and there is no writable location where a restore could be omitted; the
temporary-slot dependency on “one slot, multiple definitions” has disappeared with the deletion of
reclamation—value slots are reused by the linear-scan allocator according to live intervals, giving
the single-definition criterion in `verify_ssa` a construction-side foundation.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified facts (at the audit snapshot; current locations have been synchronized with the batch-c
split in 7c).** `generate_call_expr_ir` is now located in `src/middle/lower/expr/call.rs` (split out
of `src/middle/core/ir_gen.rs`, which no longer exists), as a single function. Its signature accepts
`func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span` /
`call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is the
decision-consumption key from RFC-039 D20). Multiple branches internally share the same
`Vec<Operand>` and perform **semantic rewrites** (the line numbers below are from the audit
snapshot; after the split, locate them by symbol):

| Line        | Semantics                                                                                                                                                    |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `7395`      | Namespace call: flatten by `slots`, then recollect—named arguments are reordered                                                                             |
| `7724`      | Struct construction: unwrap each slot in `final_args`, then recollect—fields are reordered                                                                   |
| `7835-7848` | Function call: named arguments are reordered; `7838-7846` **adds a new register with value 0** for each missing slot (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—clone before emitting instructions                                                                        |

The original form of the four reorderings:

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

The comment accompanying `7835-7848` states: “Uncovered slots: remain absent, so the type-checking
stage reports E1010. For runtime safety, fill in 0 (the normal path should never reach here).”

**Current state of named arguments (narrowed in 4.9.9)**: before semantic reordering, named
arguments are bound according to the **declaration-time formal-parameter name table** through the
shared criterion `arg_binding::bind_args_to_params`; the IR-side name table is obtained through
`lookup_param_info`, sourced from this unit’s `fn_param_names`, cross-unit method candidate groups
(`method_param_info`, queried by the qualified name in `method_dispatch_name`), and the module
export surface. Cross-unit method arms without overload resolution do not carry named arguments (the
old behavior silently discarded them; this known gap is recorded in 09 under 4.9.9 → 4.9.10). The
“fill in 0” behavior in the table above remains a runtime safety net for positional arguments and
fallback arms; the normal path cannot reach it.

**This design has two risks**:

1. **Misalignment reports no error and only produces an incorrect value.** Each of the six branches
   independently determines the final order of `arg_regs`, and an incorrect ordering assumption
   anywhere does not cause a panic.
2. **Normalized snapshots are immune to this.** 07 already records this limitation: after the
   snapshot tool renames temporary values by “first occurrence order”, “the third argument should
   have used the fifth register” is identical in the snapshot. **For this class of defects, even the
   snapshot criterion does not exist in the C4 phase.**

**Additional verification: the struct-construction path has no duplicate-slot guard for
reordering.** The `final_args` at `7724` are populated by “placing positional arguments first, then
overwriting by field name for named arguments,” and there is **no duplicate-slot check such as
`slots[idx].is_some()` before overwriting** (unlike the namespace path at `7381`, which has
one)—when a named argument silently replaces a positional argument, there is neither a panic nor a
diagnostic; moreover, the **argument evaluation order** (source order) diverges from the final
`arg_regs` order (field-declaration order). **The assertions introduced in 7d.2 cover only the three
“missing slot” cases, not “duplicate slots”**—named arguments in struct construction can still
silently overwrite positional arguments (this branch is reachable only in the “type checking has
reported an error, but IR is still generated” state; on the type-checking side, rule ③ of the shared
criterion `bind_record_ctor_args` already rejects this with E1111). This gap is recorded in the “7d
Legacy” section of [09](09-execution-wbs.md) and is not closed with 7d.

### Defect Class 3: Silent Failure of Span-Keyed Cross-Layer Contracts (**Eliminated**, 2026-10-13 / RFC-039 D20, WBS 4.5)

**Verified facts (at the audit snapshot).** The repository has **two** span-keyed cross-layer
contracts:

| Contract               | Declaration                                                                                                                       | Producer                                                                                                               | Transport                                                                                  | Consumer                                                                                                                     |
| ---------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                         | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (statement identity from dispatching `walk_stmt`) | `typecheck/types.rs:38` ← transported by `checker.rs` ← `ir_gen.rs:360` (cloned read site) | `ir_gen.rs:3103` (`ReleasePlan::consume`, the only entry point; settlement completion marker `:1095`)                        |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger in one type, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only forwards and merges)    | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held in an `ir_gen.rs` field         | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement completion marker `:1097`) |

The shape at the audit snapshot (`ir_gen.rs:1942`, **now nonexistent**):

```rust
// NLL Release: insert a Drop instruction at the statement boundary
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

`if let Some`—**if it cannot be found, it simply cannot be found: there is no else branch, no
assertion, and no counter**. If the two sides compute spans differently in any way → **the Drop
instruction silently disappears, with zero errors**. The Drop sequence of refinement types is a
central carrier of this project’s ownership semantics (`ReleasePlan` is its concrete
implementation), and its implementation used to be silent.

The same pattern at `7420` / `7493` (`if let Some(mangled) = self.overload_resolutions.get(span)`)
causes overload resolution to fall back to the default binding.

**Disposition (landed in 4.5)**: both keys were changed to the structural identity `PlanId`, and
consumption **records accounting on every hit** (the read and accounting occur in the same call). A
nonempty difference is reported at the sole settlement point as an **E-level `W1090`**—“not found”
is no longer silent. The landed form and criteria are described in [02](02-stage-contract.md) §2,
“Landed Form of Cross-Layer Contract Keys”; these line numbers (`1942` / `7420` / `7493`) are
retained as audit-snapshot evidence and are not current-state pointers.

> **`method_def_ordinals` is not span-keyed (**eliminated in 7c.3**).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the traversal order of
> definitions with the same `base_name`. Its risk was **different**: dependence on definition
> order—if generation order differs from typecheck registration order, the same function name
> resolves to a different target. Its landed form is described under “Additional Mechanism for
> Span-Keyed Problems,” mechanism three: definition names are produced once by typecheck based on
> declaration identity, and lowering only consumes them.

### Defect Class 4: Implicit spawn/lambda Handshake (Eliminated in 7c.1)

**Eliminated.** spawn and spawn-for previously required the caller to write `pending_env_vars` /
`pending_env_names` first, after which a synthesized Lambda consumed them; closure bodies separately
relied on `closure_captures` to determine whether a variable read an upvalue. Three sets of fields
bet correctness on call order and manual cleanup: a nested synthesized closure could mistake an
outer local slot with the same name for a captured value, and an early return from closure-body
generation could leak capture state into subsequent unrelated lowering.

7c.1 converged synthesized AST onto `middle/lower/synth.rs`, replacing the three shared fields with
an explicit `SynthEnv` and registering named captures as lexical upvalues. On nested-frame exit, the
symbol-table depth is restored, so error paths no longer leave capture state behind. See “`synth.rs`
Boundary” for the landed structure.

### What SSA Will Not Solve (Stated Honestly)

| Problem                                                            | Location                                                                                                                                   | Why SSA Does Not Solve It                                                                                                                                                                                                                                |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `compile_pattern` complexity                                       | `ir_gen.rs:5390-5687`, **298 lines**, 4 levels of recursion (`5473` / `5504` / `5619` / `5640`), external call site `5270`                 | The dispatch complexity of pattern matching (union payloads / tuples / structs / literals / nesting) is **inherent to the algorithm**. SSA only turns the `JmpIfNot` instructions produced by guards into `Phi`; it does not reduce the number of guards |
| `eval_const_expr` complexity                                       | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                    | Constant-folding expression coverage is unrelated to SSA                                                                                                                                                                                                 |
| Span-keyed failure (**eliminated**)                                | Audit snapshot: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`)—after 4.5, `PlanId` keys + mandatory settlement          | **SSA does not touch this layer at all** (the conclusion is unchanged). It was independently resolved by the obligation-ledger mechanism in [02](02-stage-contract.md); see “Disposition of Span-Keyed Problems,” mechanism two                          |
| Number of `Instruction` variants                                   | 75 (the `Instruction` enum in `ir.rs`; includes `Phi`, introduced by 7b.1a)                                                                | SSA adds `Phi`, for a **net change of +1** (already landed). Variants either correspond to bytecode opcodes or degrade to NOP; they do not decrease because of SSA; under option A, `Phi` is an IR-only pseudo-instruction and adds no opcode            |
| `method_def_ordinals` definition-order dependence (**eliminated**) | Audit snapshot: `ir_gen.rs:224` / `369` / `1692-1702`; landed in 7c.3, see “Additional Mechanism for Span-Keyed Problems,” mechanism three | Similar to span-keying but with a different cause; definition names are now produced by typecheck based on declaration identity, and lowering only reads them                                                                                            |

## Target Design

### Definition of the SSA Shape

**Design judgment.** The target shape is as follows.

#### Changes to the `Operand` Variants

The `Operand` enum in `ir.rs` has five variants. **Full-repository measurements** (hit counts
obtained by summing `git grep -c` by file, over all of `src/`, including tests; construction-point
counts refer to value-position constructions):

| Variant             | Full-repository measurement                                                                                                                                                                          | Disposition                                                                                       |
| ------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `Const(ConstValue)` | 35 files / 148 hits                                                                                                                                                                                  | **Retained**, unchanged                                                                           |
| `Value(ValueId)`    | 7 files / 26 hits; 0 production construction points when introduced in 7b.1a; from 7b.2 onward, `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)                     | **Retained** (introduced in 7b.1a)                                                                |
| `Local(usize)`      | 29 files / 417 hits                                                                                                                                                                                  | **Retained, but semantics split** (see below)                                                     |
| `Arg(usize)`        | 8 files / 11 hits                                                                                                                                                                                    | **Retained**, as an implicit definition at function entry (parameters are definitions in block 0) |
| `Global(usize)`     | 16 files / 26 hits                                                                                                                                                                                   | **Retained**, unchanged                                                                           |
| `Temp(usize)`       | **0 construction points** (the handling arm exists only in `OperandResolver::to_reg` and `is_register` in `codegen/operand.rs`, and was deleted with the variant)                                    | **Deleted** (dead variant, 7b.1a)                                                                 |
| `Label(usize)`      | **0 construction points**                                                                                                                                                                            | **Deleted** (dead variant, 7b.1a)                                                                 |
| `Register(u8)`      | **0 construction points** (the comment at the original variant declaration said “Added for codegen”, but codegen uses `OperandResolver` in `codegen/operand.rs` and does not construct this variant) | **Deleted** (dead variant, 7b.1a)                                                                 |

`Local(usize)` is split into two variants because it currently **carries two mutually exclusive
semantics**—“the storage location of a named variable” (which may be written multiple times) and “a
compiler temporary register” (which should be written only once):

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA value: densely numbered within a function, single definition
    Value(ValueId),
    /// Storage slot for a named local variable: addressable, multiple definitions allowed (non-SSA portion)
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` is a new `u32` type (`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`),
densely numbered within a function, **monotonically increasing and never rolled back**. The split
and `ValueId` were landed in 7b.1a (the `Operand` enum in `src/middle/ir/ir.rs`); the producer side
(`next_temp_reg` changed to produce `Operand::Value`) was landed in 7b.2 (see “Value Identification
Method” for the production form).

#### `Phi` as a New `Instruction` Variant

```rust
/// Merge point: each predecessor basic block provides one definition of this value
/// incoming is sorted by predecessor block label in ascending order (guaranteed at construction for normalization)
Phi {
    dst: Operand,                                  // Must be Operand::Value
    incoming: Vec<(usize, Operand)>,               // (predecessor label, value from that predecessor)
    span: Span,
},
```

There are three construction constraints (see the first layer in [07](07-equivalence-oracle.md)):

1. `incoming.len() == the number of predecessors of this block`.
2. The label set of `incoming` == the label set of those blocks in `blocks` whose `successors`
   contain this block’s label.
3. All `incoming` values have the same `MonoType` (**dependent on type representations already being
   converged by 03**).

The landed status of `verify_ssa` (the first three constraints were completed in 7b.1b): constraints
1 and 2 require the value table and block-level CFG, and were landed in **7b.1b** as two criteria:
“block-level predecessor count” and “predecessor label set”. The predecessor set is inferred from
`BasicBlock.successors` (`block_predecessors` in `src/middle/ir/verify.rs`); a count mismatch
reports only the count, and only a set mismatch reports the set, so the same defect is not reported
twice. Constraint 3, per-input type consistency, was landed at the same time; types are obtained
from the value table at `values[v].ty`, **reusing the existing `types_compatible`** (no third
type-compatibility implementation was introduced; convergence of type representations in 03 remains
the “hard precondition—precondition two”, and `ValueInfo::ty` will still be `MonoType` at that
point). The violation category for all three criteria is `InvariantKind::PhiConsistency`.

**Three forms where a type is unavailable (explicitly registered, not silently allowed)**: an empty
value table ⇒ no basis for judgment (the constant form for module init / top-level statements, the
`value_mode=false` path); a nonempty value table with an out-of-range `ValueId` ⇒ report a
violation; a non-`Value` operand (`Const` / `Local` / `Arg` / `Global`) ⇒ no value-table type
source, so no judgment is made.

**Verified preconditions (fulfilled in 7b.3)**: before 7b.3, every production construction of
`BasicBlock.successors` in the repository used `Vec::new()` (block-level predecessors were always
empty, and the predecessor-count and predecessor-set criteria were then carried by synthetic
fixtures). **From 7b.3 onward, block-level `successors` are populated for real by `partition_blocks`
in `src/middle/ir/ir.rs` at every production construction point** (all six `lower` sites and the
codegen synthetic function-body constructor use this sole entry point; `lower` products include loop
/ branch blocks with multiple blocks, multiple outgoing edges, and back edges). The
predecessor-count and predecessor-set criteria therefore have data on real IR—direct-driver tests on
true lowering products pin this registration-consumption loop. The production construction points of
`Phi` are still 0 (production belongs to a later batch), and when they are introduced they will be
directly constrained by this criterion.

7b.1a introduced only the variant: lowering has 0 production construction points (still 0 today;
production belongs to a later batch). The consumer side in `translator.rs` was landed in **7b.3**:
option A expands it at block entry into a sequence of `Move` instructions (groups placed at the
merge block’s entry, existing `JMP`s between groups skip them, and incoming-edge jumps are
redirected to the group start according to the predecessor). The `Phi` arm of
`translate_instruction` is an unreachable E8001 defensive arm (`executor` never sees `Phi`).

**Disposition of the guard issue at `3632-3638`**: the current reclamation in `generate_block_ir`
has an `if result_reg.is_none()` guard (the comment at `3626-3631` explains that for
expression-operand-position blocks, the outer scope may hold sibling argument temporaries that live
across blocks). After SSA conversion, this guard is **no longer necessary**—because temporary values
are no longer rolled back, and sibling arguments that live across blocks hold their own `ValueId`,
which cannot be affected by rollback. **This is where SSA conversion genuinely simplifies the code
rather than merely renaming it.**

#### Value Identification Method

**Design judgment**: do not perform memory-to-register promotion (mem2reg), do not introduce
virtual-register numbering, and **perform explicit renaming only**. The reasons are:

- YaoXiang’s `&` / reference / ownership semantics make “which slots can be promoted to registers” a
  **type-system problem**, not a CFG problem. It has been verified that `LocalSlot::ty: MonoType` in
  `ir.rs` carries complete type information, but determining “whether this `MonoType` can be
  promoted to a register” requires the converged type representation from 03 and cooperation with
  refinement-type rules. **Implementing mem2reg before 03 is guessing.**
- Explicit renaming only requires changing the return-value semantics of `next_temp_reg()` in one
  place (`src/middle/lower/scope.rs`) and deleting the three rollbacks, **without touching the
  control flow of any lowering algorithm**.

The value-table shape (**landed in 7b.1b**): `FunctionBody::Code` gains `values: Vec<ValueInfo>`,
where

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (from the eliminated named slot); None means a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // Basic-block label where the definition occurs
}
```

The accessors have the same shape as existing accessors (`impl FunctionIR` in
`src/middle/ir/ir.rs`): `values()` is read-only and returns an empty table for TypeDecl (mirroring
`locals()`); `values_mut()` is mutable and panics for TypeDecl (mirroring `blocks_mut()`).

**Production form (landed in 7b.2)**: `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` in the current function body’s value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The landed form is as follows:

- **Counter isolation**: `ValueId` is issued by an independent `next_value: u32` counter. Each
  function body starts at 0, increases monotonically, and is never rolled back; `NestedBodyGuard`
  saves and restores it together with the value table (one set per function body). The three
  statement-level reclamations roll back only `next_temp` (slots) and do not touch `next_value`;
  each curry layer resets it (one `FunctionIR` per layer). Module init / top-level statements have
  no value table—when `value_mode=false`, `next_temp_reg` degrades to the old `Local` slot
  allocation, leaving the init sequence unchanged.
- **Source of `ty`** (only information already available to lowering; no new type inferencer is
  introduced): literals use `ConstValue::mono_type()` (the constant-type mapping converges with the
  verifier’s mapping into a single source); variables / calls obtain the type-check result and
  binding-function return type at the `generate_expr_ir` entry point; comparison / logical /
  string-family / forward propagation are completed at function-body finalization according to
  instruction semantics. When unavailable, an **explicit unknown `MonoType::TypeRef("?")`** is used
  (no silent `Int(64)` placeholder; `LocalSlot.ty` is never read). Across 232 snapshots: of 9,425
  values, 7,080 have real types and 2,345 (24.9%) have explicit unknown types; unknowns are
  concentrated in call / field / index / container-construction forms.
- **`defining_block`**: takes the current block label during generation; **block splitting landed in
  7b.3** (the true lowering of a `while` body has multiple blocks), but the field is still populated
  from the generation-time `cur_block_label` (currently always 0), so it does not yet match the
  actual defining block. When 7b.4 regenerated 232 snapshots, this field was not changed (the
  `@block` entries in the `values` section did not drift). Correction must be performed in the same
  batch as regeneration of the `values` section and is **explicitly handed off to the `Phi`
  production batch**.
- **`debug_name`**: always `None` (named variables remain `Local` and are not migrated to the value
  table).
- **Indexing**: `value_slots: Vec<usize>` (index = `ValueId`) uses the same index space as `values`
  and records the value-to-frame-slot mapping; from 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`). Codegen’s `OperandResolver` only consumes this mapping
  and does not allocate.

`values` and `locals` coexist: `locals` carries addressable named variables (which may have multiple
definitions), while `values` carries single-definition SSA values. **The existence of `locals` does
not violate SSA**—it is the “storage” portion outside SSA (LLVM’s alloca model).

**Division of responsibility with `LocalSlot::origin`**: these are **two dimensions** and must not
be conflated—`LocalSlot::origin` (the **slot-identity** field landed on the origin side in 2.1.4,
recording the generation `FrameId` to which the slot belongs) answers “which frame owns this slot?”,
whereas `ValueInfo.defining_block` answers “in which basic block is this SSA value defined?”. Value
identity belongs to `ValueInfo`, and slot identity belongs to `LocalSlot::origin`; 7b.1b only added
the value table and **did not change `LocalSlot::origin`** (zero changes measured).

#### Change-Size Estimate

| Item                                                                | Estimate                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `next_temp_reg` changes                                             | ~15 lines                             | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Delete three statement-level reclamations                           | −15 lines                             | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Converge six save/restore sites into RAII                           | Net ±0 lines                          | See “Item-by-Item Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `ir.rs` structural changes                                          | +120–180 lines                        | `ValueId` / `Phi` / `ValueInfo` / value table; **the first two landed in 7b.1a and the latter two in 7b.1b** (measured: `src/middle/ir/ir.rs` +37/−3 in 7b.1a and +36/−0 in 7b.1b ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` +63/−14 in 7b.1a and +162/−13 in 7b.1b ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Add a `Phi` arm to `translator.rs`                                  | +25–40 lines (pending 7b.3)           | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| `executor/`                                                         | **No changes**                        | Option A: `Phi` is an IR-only pseudo-instruction expanded into a Move sequence by `translator.rs`; it does not enter bytecode (decision three)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| Call sites that change temporary values to produce `Operand::Value` | Mechanical replacement (pending 7b.2) | **Measured** (`git grep -c` summed by file, all of `src/`, including tests): `Operand::Local(` has 415 occurrences across 28 files, including 332 across 14 files in `src/middle/lower/`; the change-production point for temporary values is the single `next_temp_reg` site. **Measured in 7b.2 (baseline revision remeasurement and net landed change):** `next_temp_reg()` has 140 call sites across 14 files; the `result_reg: usize` parameter chain covers 35 functions plus 3 `Option<usize>` result positions; `src/middle/lower/` contains 342 `Operand::Local(` occurrences. Across `src/`, the code brush totals +23319/−12495, of which regenerating 232 IR snapshots contributes +21866/−11950, while source and tests net +1453/−545 (mechanical replacements and normalize rendering, mono projections, and six direct-driver tests; this also includes five error-code artifacts committed with the brush) |

### Item-by-Item Disposition Table

| Defect class                                        | Eliminated by SSA?         | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                        | Criterion                                                                                                          |
| --------------------------------------------------- | -------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **1. Multiple definitions and manual save/restore** | **Yes (resolved in 7b.4)** | The seven nested function-body entry points are consolidated into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and the counters), so “forgetting to restore” becomes a compile error; the three statement-level reclamations were deleted with 7b.4 (the allocator reuses slots according to live intervals), and temporary values no longer consume `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose` / `verify_ssa`                                      |
| **1b. Inconsistent interpretation**                 | **Yes (landed)**           | Unified in `finalize_code_body` in `src/middle/lower/scope.rs`: table retrieval follows `frame_slots`, the E3014 budget check and table retrieval occur at the same point with the function-body span, and all six function-body shapes are covered; `MAX_REGISTERS` has exactly one repository-wide definition                                                                                                                    | Corpus differential + zero snapshot drift                                                                          |
| **1c. Three statement-level reclamation criteria**  | **Yes (landed in 7b.4)**   | The three reclamations, the `result_reg.is_none()` guard in `generate_block_ir`, and the `temp_floor` bookkeeping were deleted; slot reuse belongs to the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                                                          | C4: behavioral equivalence (403/403) + invariants                                                                  |
| **2. `arg_regs` semantic reordering**               | **Partially**              | SSA turns “using the wrong register” into “using the wrong value ID,” which dominance checks can catch, but **the reordering logic itself remains**. Actual elimination depends on function decomposition—each of the six branches pushes independently, with ownership of `arg_regs` retained at the top of the function                                                                                                          | First-layer dominance invariant (snapshots are immune)                                                             |
| **3. Span-keyed failure**                           | **No**                     | SSA does not touch it. See “Additional Mechanism for Span-Keyed Problems”                                                                                                                                                                                                                                                                                                                                                          | `test_release_plan_spans_consumed` in 07                                                                           |
| **4. Implicit ordering dependency**                 | **No**                     | See “`synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                                          | Guaranteed by code structure and review; the original gate script was canceled by the user’s 2026-11-24 decision D |
| `compile_pattern`, 298 lines                        | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                                      | —                                                                                                                  |
| `eval_const_expr`, 191 lines                        | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                                      | —                                                                                                                  |
| 75 `Instruction` variants                           | No (+1, landed)            | `Phi` was introduced in 7b.1a; under option A it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                                               | —                                                                                                                  |

### Register Allocator: In-House Implementation or Existing Crate

**Verified facts (decisive)**:

1. `Operand::Register(u8)` has **0 construction points repository-wide**—the variant is no longer in
   the `Operand` enum in `ir.rs` (deleted in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper bound of 255 (exceeding it
   reports E3014); `Operand::Value` is resolved by the allocator introduced in 7b.4 through
   `value_slots` to a frame slot (`>255` reports E3014; no mapping reports E3017 with the
   instruction span).
3. `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50 `translate_*`
   functions, with function bodies distributed across `101-1558`) produces
   `BytecodeInstruction::new(opcode, operands)`, where opcodes come from
   `src/backends/common/opcode.rs` (83 constants).
4. `src/backends/interpreter/executor/ops/` is the interpreter’s opcode-dispatch family.

**Conclusion**: the so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Evaluation of three approaches**:

| Approach                                             | Evaluation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `regalloc` / `regalloc2` (from the rustc lineage)    | **Not adopted.** Both take rustc’s `Function` trait and MIR’s `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would need to implement the complete trait set (CFG, liveness, spill slots, scratch), yielding **500+ lines of adapter code for zero benefit**, because there is no real register file to color. Moreover, rustc itself only uses linear scan at this point (when `enable-llvm` is disabled)                                                                                                                   |
| `graph-alloc` family                                 | **Not adopted.** Same reason, and the API is less stable                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| **In-house linear scan (simplified Chaitin-Briggs)** | **Adopted (landed in 7b.4).** What YaoXiang actually needs is to map each `ValueId` to a non-conflicting `u8` stack slot according to its live interval (`OperandResolver` already has a `u8` contract and the E3014 upper bound). Implemented in `src/middle/lower/regalloc.rs`: block-level `successors`, backward dataflow, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`, with overflow returning `Budget`, which `finalize_code_body` reports as E3014 (with the declaration span) |

**Landed measurements (7b.4)**: the two corpus cases that previously exceeded the limit (354 / 323
monotonic slots) now use **15 / 24 frame slots** (344 / 304 values) after allocation, and the
remaining 403/403 corpus cases are behaviorally equivalent; E3014 henceforth means only “frame slots
after allocation >255”. Block-layout and liveness facts have been extracted into
`src/middle/lower/liveness.rs` (shared by value-slot allocation and value-release facts), with
back-edge forms exposed through the `wrapped` set. The `Phi` production batch must first remeasure
`defining_block` (listed together with back-edge forms as a precondition). **Overflow handling**:
`u8`/255 is still treated as an error by the budget gate—this article does not solve “insufficient
registers in a large function” (a downstream consequence of `compile_pattern` recursion depth).

The dev-dependencies at `Cargo.toml:37-39` are only `criterion` / `proptest`; `[dependencies]`
contains no regalloc / petgraph / graphlib—introducing any such crate would add a new dependency
surface.

### Local Release Facts (#614)

**Definition**: `Instruction::Drop { src: Operand::Local(slot) }` means “the holder of this local
slot will no longer read it”; it is a **release fact**, not “the object currently stored in the slot
is destroyed at this instant”. The interpreter’s `DROP` is a no-op (the Nop group in
`src/backends/interpreter/executor/ops/control.rs`), so it has zero impact on VM corpus cases; AOT
consumes it according to its own ownership model (release the slot’s current object + write zero),
premised on “the same slot is not read after its Drop”.

**Release-point criterion** (`build_release_plan` in `src/frontend/core/sema/layers/ownership.rs`):
every local binding has **exactly one** release fact across the entire IR—

- Ordinary bindings: at the **exit of the scope in which they are declared**—when `walk_stmts` exits
  a scope, it assigns `VarOp::Drop` to the `PlanId` of the scope’s last statement (RFC-009 §RAII
  “automatic release at scope exit”);
- `for` iteration variables: at the **end of each iteration** (SPEC syntax §3.9.1, “after each
  iteration ends, the binding created by that iteration is destroyed”)—`walk_for` places both
  Declare and Drop inside the back edge; if the loop body is empty, it falls back to the boundary of
  the `For` statement itself;
- Formal parameters are not included in the plan (the caller releases them); already-moved bindings
  are not included (ownership has been transferred).

**The consumer of a borrow token is not a release boundary**: automatic borrowing (`&T` arguments)
creates a transient read token for the argument variable and registers a consumer at that call node.
Before the fix, `build_release_plan` also treated “the statement containing the token’s final
consumer” as a release boundary, causing a release every time a borrow was passed. Token liveness
serves only borrow-conflict detection (E2018/E2014) and does not participate in ownership release.

**Binding forms not present on the production surface**: destructuring assignments (`a, b = ...`)
and `spawn for` iteration variables currently have no release facts and are treated as leaks—they
did not have them previously either (not a gap introduced by #614).

**Landed measurements (#614)**: across 233 corpus snapshots, `Drop %N` fell from 1156 to 802
(function bodies 1147 → 793; the module-init section remains at 9); slots receiving two or more
Drops fell from 199 to 0, and the maximum per slot fell from 15 to 1; every slot has exactly one
release fact in each complete IR. Seventy-eight IR snapshot files were regenerated; the difference
for `test_release_plan_spans_consumed` remains empty (D41/W1090). See the criterion in
`src/middle/ir/tests/local_release.rs`.

### Value Release Facts (#591)

**Definition**: `Instruction::Drop { src: Operand::Value(v) }` means “the IR will no longer read
this value”; it does not mean “the object is destroyed at this instant”. AOT consumes it according
to its own ownership model (RC records one fewer owner; the scalar path remains a NOP); the
interpreter’s `DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so this fact
has zero impact on VM corpus cases.

**Release-point criterion** (`plan_value_releases` in `src/middle/lower/release.rs`, issued
**before** slot allocation):

- After the value’s last use within its block;
- And the value **does not live beyond that block** (`v ∉ live_out[b]`)—a `Phi`’s `incoming` is
  recorded in the predecessor’s `live_out`, so it is not treated as a use inside the merge block;
- A value returned by `Ret` escapes and cannot be inserted after the terminator, so no release is
  issued when the anchor is a terminator;
- Values in back-edge/use-before-def situations (`Liveness::wrapped`) receive no release—linear
  “last use” is not the last use on every path, and early release is a class-D silent incorrect
  value.

**Explicitly conservative boundaries where no release is issued**: values with no users (dead
definitions); values used only as a `Phi` incoming (the predecessor exit uses them, and the
successor block has no use point, so a safe landing point requires edge splitting); `wrapped`.

**Insertion order**: `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (inserts
`Drop`, renumbers the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using old-to-new flattened
indices, and rebuilds blocks through `partition_blocks`) → `allocate_value_slots`. Insertion
precedes allocation because `Drop` is an ordinary use (`use_operands` includes `src`), and liveness
intervals and the backend see the same facts. Jump targets must be renumbered after insertion
because a target is an **absolute flattened index** within the function (the coordinate contract of
`partition_blocks`).

**Landed measurements (#591 phase two)**: across 232 snapshots, `Drop vN` rose from 1802 to 2737 (of
which multi-block functions account for 899 instructions / 67 functions); `locals_total` did not
change (no increase in frame slots); the corpus differential is empty at 412/412.

### Decomposition of `generate_call_expr_ir` (Landed in 7d.1)

Before decomposition, it was a single 920-line function (746 lines at the audit snapshot; 920 lines
after moving into `middle/lower/expr/call.rs`) responsible for six call shapes. The landed form is:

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

**Two corrections to assumptions in the old sketch**: ① The original design assumed that “SSA has
reduced `arg_regs` to one `ValueId` per argument, and the six branches only push without
reordering”—this premise does not hold in the current tree. C1 requires order preservation, so the
landed implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`) and places all of them in `CallArgs`, rather than scattering them across
branches. ② The original names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` /
`emit_method_call` do not match the six landed names; the table above is authoritative.

**Converged inline copies** (eliminated during decomposition rather than copied verbatim):
positional argument evaluation 5→1, named-argument slot insertion 2→1, reconstruction in slot order
2→1, and positional/named index conversion 4→1.

**Assertion of “fill in 0” in 7d.2**: the three identical `unwrap_or_else` branches that emitted
`Load 0` now return the existing `E3005` (`ErrorCodeDefinition::ir_internal_error`), carried by
`CallArgs::require_complete_slots` (not the sketch’s `fill_missing`); the **only retained** zero
value is for empty construction `Pair(Int)()`—this is the legal zero initialization specified by
SPEC §4.3, and the corpus case `generic_constructor.yx` asserts `z.first == 0`.

**Criteria**: the purely moved portion has C1 snapshot zero-diff + 412 byte-for-byte-identical
corpus cases; the assertion portion has C4 (four new direct-driver cases; the old implementation
fails and the new implementation passes).

### Function-Value Conversion of Local Lambda Bindings (#599 Landed)

`f = (x: Int) => x + 1` is a **function-value binding**: the name’s static type is
`Fn{parameters, return position}`, and call sites use an indirect call through the function value.
The landed form (`Assign` arm in `src/middle/lower/stmt.rs` and `src/middle/lower/expr/closure.rs`)
is:

- Lambda bodies are still lifted into named functions; recursion and static-call forms are
  unchanged;
- The lifted function’s return position takes the **tail value type of the function body** (RFC-010a
  rule ①: the value of a function body = its tail expression). Previously, an unannotated lambda
  always recorded `Void`, contradicting the `Ret` of an `Int` tail; when a consistent and
  determinate tail type cannot be obtained, it remains `Void` and is not guessed;
- The binding site emits `MakeClosure` into that binding’s local slot and registers
  `Fn{parameters, return position}` in `local_fn_value_types` (`src/middle/lower/mod.rs`);
- The `Var` arm of `expr_value_type` uses this fact when sema’s local type has not converged, so the
  callee of `CallDyn` has a concrete function-value type—AOT checks parameters and the return
  position item by item, and the value table does not record unconverged types;
- Call sites change from name-based `Call` to `CallDyn` (`is_static_fn_name` treats a local binding
  as a value).

**Boundary**: a local lambda binding with an `Fn` annotation remains a static `Call` (the return
position comes from the annotation). Some partial implementation headers
(`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`) have call-argument positions that differ
from the lifted function’s formal-parameter positions; static `Call` ignores the extra positions,
while converting to a function value would change the calling contract. This is outside the
criterion.

**Criteria**: `src/middle/ir/tests/local_lambda_value.rs` directly verifies the lifted function’s
return position, the landing point of `MakeClosure`, and both ends of `CallDyn` (direct call /
passed as an argument / nested call / rebound inside a lambda body); the corpus snapshot
`tests/yaoxiang/01-syntax/functions/lambdas.yx` was regenerated in the same commit, and the same
source in the VM’s two execution modes is asserted successfully in
`src/middle/lower/expr/tests/closure.rs`.

### Completing the Closure-Body Type of Returned Closures (#600 Landed)

The returned closure in `make: () -> ((Int) -> Int) = () => (x) => x + 1` previously had two type
gaps: the value type of the closure body’s (`closure_0`) last expression was explicitly unknown
(`TypeRef("?")`), and the `MakeClosure` destination in the curry wrapper layer
(`make: () -> (Int) -> Int = { (x) => x + 1 }`) was also unknown. AOT rejects with a location in the
two places “closure-body value type is explicitly unknown” and “unsupported type,” so `make()(2)`
could not produce usable IR. The root cause is that sema’s `local_var_types` is keyed by **name**,
and inferred parameters often stop at type variables. Lowering itself knows the parameter
declaration type (annotation / return-position inner Fn / sema’s lambda-result type) but did not use
it for `Var` reads in the body.

The landed form (`src/middle/lower/scope.rs`, `expr/closure.rs`, `stmt.rs`, and `curry.rs`) is:

- **In-frame parameter-slot types** (`frame_slot_types`, slot number → `MonoType`): after
  `register_local`, the parameters of all six function-body shapes register their declared types;
  only **real sources** (author annotation / declaration from the same position / sema’s
  lambda-result type) are registered. The `Int(64)` placeholder serves only frame layout and is not
  written to the value table. Frame boundaries are saved/restored together by `NestedBodyGuard`.
- **Upvalue capture types** (`frame_upvalue_types`, upvalue index → `MonoType`): before
  `MakeClosure`, the environment operand at the closure-creation site (value-table type /
  outer-frame parameter-slot type / constant / global-slot declared type) is finalized, giving
  `LoadUpvalue` in the body a type fact; untyped captures remain explicitly unknown.
- **`Var` arm of `expr_value_type`**: sema is authoritative once converged; otherwise, the current
  frame’s type ledger is queried by **binding location** (slot number / upvalue index), so same-name
  shadowing does not mix types; it then falls back to #599’s local function-value table and sema’s
  unconverged type. If no type can be obtained, it becomes explicitly unknown and is not guessed.
- **Curry wrapper-layer return value**: the `MakeClosure` destination type = the next layer’s
  signature. The parameter table comes from `curry_layer_param_types` (derived from the same source
  as the next layer’s `FunctionIR` `params`), and the return position comes from
  `MonoType::from(layer.return_type)`, so the value-table type agrees item by item with the next
  layer’s actual signature, and the callee of `CallDyn` can be checked.

**Boundary**: closures capturing outer values are still rejected on the AOT side at phase 2
(environment pointers); this item only supplies IR type facts. The **result type of calls inside a
closure body** remains the sema fact at the call site (the #593 surface); a parameter with neither
an annotation nor a declaration source (such as the free parameter of an unannotated local lambda)
still becomes explicitly unknown, and a placeholder is never treated as a type.

**Criteria**: `src/middle/ir/tests/returned_closure_body.rs` directly verifies the `Ret` value type
of a closure-body tail, the `MakeClosure` destination function-value type, and both ends of
`CallDyn` (parenthesized return / curry chain / two-level return / capturing function parameter);
`src/middle/lower/expr/tests/closure.rs` asserts consistent behavior in the Embedded and Standard
execution modes for four forms; snapshot drift (`paren_return_fn`, `curry_value_fix`, `closure*`,
`generics/*`, `imports`, and 15 others) was regenerated in the same commit and manually checked item
by item: only explicitly unknown types were replaced with types from existing sources, and no
instruction was rewritten.

### `synth.rs` Boundary: Turning Implicit Callbacks into an Explicit Synthesized-AST Boundary

**Landed form**: `src/middle/lower/synth.rs` is the only module in L3/L4 production code permitted
to construct `ast::Expr` / `ast::Stmt` / `ast::Type`. Pattern matching, read-only queries, and test
fixtures are not synthesis. The current production synthesis points are spawn’s Lambda/Stmt and
spawn-for’s Lambda, all through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field and is not
pretended to be consumed by AST helpers. It contains runtime environment operands and named capture
names, and the caller passes it explicitly to `generate_expr_ir_with_env` along with the synthesized
node:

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

- spawn and spawn-for construct `SynthEnv` and pass it explicitly to lowering along with the
  synthesized Lambda; they no longer prewrite `pending_env_vars` / `pending_env_names`. The total
  environment-slot count is derived from `env_vars.len()`, and named upvalues are offset from the
  length of the anonymous prefix; consequently, spawn-for’s anonymous iteration value, outer
  captures, and parameters each occupy their intended positions.
- Ordinary lambdas complete the environment through the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawns all traverse the same collector, while generator
  variables and nested parameters are excluded by lexical scope.
- Closure bodies register `SynthEnv` as `BindingLocation::Upvalue` in the existing symbol table.
  Variable reads and namespace-shadowing queries share this lexical binding and no longer read
  `closure_captures`.
- Nested closures first read the outer upvalue through `capture_operand`, then pass the value to the
  inner environment; they no longer mistake an outer local slot with the same name for a captured
  value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates it to that depth on exit,
  including early return through `?`, so capture bindings do not leak into subsequent unrelated
  lowering.
- Sema’s expression-body function check parameterizes existing inputs with
  `body_stmts + expression_body + span`, calls `check_expr` directly, and reuses tail validation; it
  no longer synthesizes Block/Stmt/Expr. There is no sema→middle/lower reverse dependency or
  additional architectural exception.
- SpawnFromList shares the `env + [anonymous item]` argument layout in Embedded and Standard and
  injects the same environment into upvalues. The anonymous iteration value is fixed at `env[0]`,
  named captures are read after the anonymous prefix, and parameters begin after the complete
  environment.
- Dual-runtime behavior tests explicitly call main() and separately assert, within a spawn-for task,
  both an item value without captures and an item plus an outer capture; the no-capture form also
  covers the regression restoration introduced by 74febd1f. IR assertions and actual execution are
  recorded separately; zero drift across the 403 existing corpus cases does not masquerade as
  behavioral coverage for this form.

**Criteria**: D22’s AST-synthesis boundary is guaranteed by code structure—L3/L4 production code
constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in `src/middle/lower/synth.rs`; pattern
matching, read-only queries, and test fixtures are not synthesis; synthesis sites outside `synth.rs`
are rejected during review. The original `scripts/ci/check-synth-boundary.py` and the CI
`synth-boundary` job were deleted under the user’s 2026-11-24 decision D and are no longer
maintained as automatic scanning gates: heuristic token scanning cannot cover arbitrary legal use /
alias / re-export forms (even after successive fixes, it remained bypassable through `pub type`
re-exports), and maintenance cost exceeds the benefit.

D1/D2: `SynthEnv` and `BindingLocation` are both new internal types introduced in this batch, not
reused existing types. The former centralizes the producer-side environment operands, named items,
and slot derivation into one explicit parameter; the latter promotes the former
`SymbolEntry.local_idx` to a discriminable Local/Upvalue location. The alternatives were to continue
passing three shared fields (which cannot prevent nested overwrites and erroneous residue) or to
pass only `Vec<Operand>` (which cannot express the correspondence between the anonymous prefix and
named captures); both were rejected for correctness reasons. The new concepts are not synonymous
with existing AST/consumption-ledger concepts and require neither import aliases nor conversion
tables.

### Disposition of Span-Keyed Problems (the Part SSA Cannot Solve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism one: consumption-coverage assertion (mandatory, lowest cost; replaced by a stronger form
on 2026-10-13).** 07 defines `test_release_plan_spans_consumed` (now settled by `PlanId`). This
article’s original supplement proposed making it a **runtime count** rather than merely a test; the
landed form is stronger—**a consumption ledger (`ConsumptionLedger<K>`) + a single settlement point
(E-level `W1090`)**. It adds no diagnostic code and does not rely on an internal ir_gen counter to
prove itself:

```rust
// near ir_gen.rs:341
// Record how many plans typecheck handed over
self.release_plan_total = type_result.release_plan.drops.len();
// On each hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: E3xxx NLL release plan was not consumed by IR */);
//   }
```

**Why this works**: a `drop()` instruction for a non-`ref` local is runtime-observable (destructor
side effects), but **“a drop that should have happened did not happen” may not immediately crash
under YaoXiang’s current value semantics and Arc/Rc model**—which is exactly why it was silent.
Counting turns “silent” into “detectable”.

**Mechanism two: change span keys to `DefId` or explicit plan IDs (**landed on 2026-10-13**: RFC-039
D20 / WBS 4.5 implements this mechanism as a `PlanId(u32)` structural-identity key + mandatory
consumption settlement; see the landed form in [02](02-stage-contract.md) §2, “Landed Form of
Cross-Layer Contract Keys”).** The fundamental fix is **not to use Span as a key**. `Span` is a
source location and can drift because of macro expansion, `include`, and multi-file merging.
`FunctionIR` already has a `def: Option<DefId>` field (`ir.rs:677`), demonstrating that DefId is
available at the IR layer. **Design judgment**: introduce `PlanId(u32)` for `ReleasePlan` and
`overload_resolutions`, assign it when ownership / overload resolution produces the entries, and
match against `PlanId` when the IR consumes them. **This belongs to 02’s obligation ledger
(`Obligations`) and should be implemented together with [02](02-stage-contract.md), not in this
article.**

**Mechanism three: definition-order dependence of `method_def_ordinals` (independent small item,
**landed on 2026-11-25**).** The field was originally a `HashMap<String, usize>` whose key was the
module-unqualified `"{type_name}.{method_name}"`, assigning mixed names with `#N` suffixes according
to definition traversal order—if typecheck’s registration order differed from lowering’s definition
order, same-named methods could resolve to different targets. **Landed form**: at the same point
where typecheck registers overload candidates, it **produces names once** as
`method_def_ir_names: HashMap<PlanId, String>` (bare names or mixed names with `#N`) and passes them
to IR generation through `TypeCheckResult`. The key is the **`PlanId` of the method-declaration
statement** (an AST structural identity, the same form as D20)—`DefId` is not allocated until the
end of lowering’s `assign_defs`, so it does not exist on the typecheck side. Lowering only reads the
name by declaration identity, and **a miss fails loudly with E3005** (it does not fall back to the
bare name—falling back would disguise the fact that “the definition name and call name come from
different sources” as a runnable program). The mutable counter and its write site were deleted, and
definition names no longer have a second derivation entry point.

### Tracking Hardcoded Discards

`impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`) originally had three
hardcoded discards; after the 7e review, there are **two real losses + one false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                                                                       |
| -------------------------- | -------------------- | ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Real loss**: the closure upvalue-slot count becomes zero after a `.42` round trip; persisted with v5 (7e.1)                                                                                                                                                                                                                                                           |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive**: the field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030 option A once used `Throw` as a carrier but was not adopted; the 2026-12-04 review deleted it, and RFC-036 rejected an in-process catch boundary) ⇒ there is no “lost data”; it is a dead field and is not persisted. **Deleted (6753bbe, P10 S6.1)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Real loss**: the global table (names + types) becomes zero after a round trip; persisted with v5 (7e.3), with the carrier and function signature both using `MonoType` (7e.4)                                                                                                                                                                                         |

**Criterion (decision D52)**: an empty table with no producer is not lost data; it is a dead
path—the same criterion as D32. Only a table with a producer whose container is not persisted
represents data loss. Therefore, `2312` / `2341` were included in P7 batch e (7e); `2315` was not
persisted and, as a dead field, **was deleted with P10 S6.1 (6753bbe)**; the remaining opcodes in
the exception family (`THROW`) were also deleted in the 2026-12-04 review (no producer). A single
version bump covers both real losses (`VERSION` 4→5, D17); `.42` is a build artifact, and
cross-version compatibility is not a goal.

**The third format distortion in the same 7e batch**: the `.42` type-number table is irreversible
and has collisions—`Int(64)` and `Float(32)` are both `9`, and `Float(64)` reads back as
`TypeRef("_")`. The number table was changed to be reversible and collision-free (7e.4), and the
writer now rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Knock-on Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                                     |
| ------------------------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Add `ValueId(u32)` type                                                   | File header (`ValueId` definition)            | New (**landed in 7b.1a**)                                                                                  |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**landed in 7b.1a**)                                                       |
| Add `Phi` variant to `Instruction`                                        | End of the `Instruction` enum (`Phi` variant) | **+1 variant** (**landed in 7b.1a**; the enum now has 75 variants)                                         |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | +1 field (**landed in 7b.1b**)                                                                             |
| Add `ValueInfo` structure                                                 | `ValueInfo`                                   | New (**landed in 7b.1b**)                                                                                  |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**landed in 7b.1b**, with the same shape as existing accessors) |

The `pub use ...ast::Type` at the file header is **not changed by this article**—it is in the scope
of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **single converged type**.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                        | Location                              | Nature                                                                                              |
| ----------------------------------------------------------------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use the “expand to Move at runtime” strategy | `127-554` (currently **66** variants) | +1 or +0 variants (see below)                                                                       |
| Add a `Phi` arm to `opcode()`                                                 | `558`                                 | Mandatory (`BytecodeInstr` has an exhaustive match)                                                 |
| Add a `Phi` arm to `size()`                                                   | `649`                                 | Mandatory                                                                                           |
| Add a `Phi` arm to the `From<BytecodeFile>` decoding match                    | `943-2350`                            | Mandatory                                                                                           |
| Correct `upvalue_count: 0`                                                    | `2312`                                | Incidental fix in this article (in-memory format; persistence requires a `VERSION` bump, see below) |

**The bytecode form of `Phi` requires a design decision**. Two options (**design judgment: recommend
A**, for the reasons under “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded by `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the beginning of the block,
  selected by predecessor block index. **No new opcode is added**, and the `.42` format does not
  change. The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode + predecessor-index encoding, with the interpreter maintaining register
  versions on jumps. **This requires changes to the `executor/` state model + the `.42` format + the
  version number**. The only benefit is size.

The decisive reason for choosing A is that a `.42` format change triggers version-number issues and
a full compatibility discussion, **while A’s size cost is irrelevant in interpreted execution** (the
interpreter executes Move, not Phi).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*` functions, distributed across `101-1558`)

| Change                                                       | Location                                                                                                                         | Nature                                                                                  |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                                 | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add arm                                                                                 |
| `Instruction::Phi` translation arm                           | Inside the dispatch match, before `Free`(533)                                                                                    | New branch, expanded into a Move sequence (option A)                                    |
| Existing nine NOP-degradation locations **remain unchanged** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as nine**: `655-657` covers two variants, and `658-660` covers four variants |

**SSA conversion does not reduce the NOP count.** These nine degradations represent gaps between IR
expressiveness and bytecode expressiveness; SSA conversion does not touch them.

#### `src/backends/interpreter/executor/`

With option A, `executor/` requires **no changes**—`Phi` disappears during the `translator.rs`
phase, before it can be observed by the interpreter. **This is the second decisive reason for
choosing A.**

`BytecodeInstr::Switch` at `executor/ops/control.rs:90` has an active implementation, but **no**
`Switch` / `BrTable` / `JumpTable` variant exists in `ir.rs` (all three names have zero hits in
`ir.rs` measured)—**this is a reverse gap**: the bytecode layer has instructions that the IR layer
cannot produce. It does not affect this article, but it is recorded here because it shows that “IR →
bytecode” is not surjective.

The dispatch match in `executor/debug.rs:194` likewise requires no changes (no new opcode under
option A).

### Compiler Change List

**File by file and function by function.** All line numbers are the **starting points** of changes
(verified by measurement):

| No. | File                                                                      | Location                                                                           | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `src/middle/ir/ir.rs`                                                     | `Operand` enum definition                                                          | Add/remove `Operand` variants (**landed in 7b.1a**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2   | `src/middle/ir/ir.rs`                                                     | End of the `Instruction` enum (`Phi` variant)                                      | Add `Instruction::Phi` (**landed in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 3   | `src/middle/ir/ir.rs`                                                     | `FunctionBody::Code`                                                               | Add `values` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 4   | `src/middle/ir/ir.rs`                                                     | `ValueInfo`                                                                        | Add `ValueInfo` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 5   | `src/middle/ir/ir.rs`                                                     | `values()` / `values_mut()` accessors                                              | Add accessors (**landed in 7b.1b**, with the same shape as existing accessors)                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 6   | `src/middle/ir/ir.rs`                                                     | `pub use ast::Type`                                                                | **Leave `pub use ast::Type` unchanged** (in the scope of [03](03-type-unification.md); recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 7   | `src/middle/core/ir_gen.rs`                                               | `884-891` `next_temp_reg`                                                          | Return `Operand::Value`, increasing monotonically without rollback (**landed in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; add an independent `next_value` counter starting at 0 per function body; the three statement-level reclamations roll back only `next_temp` and do not touch it)                                                                                                                                                                                                 |
| 8   | `src/middle/core/ir_gen.rs`                                               | `1954-1959`                                                                        | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 9   | `src/middle/core/ir_gen.rs`                                               | `3632-3638`                                                                        | **Delete** statement-level reclamation (including the `result_reg.is_none()` guard)                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 10  | `src/middle/core/ir_gen.rs`                                               | `4737-4742`                                                                        | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 11  | `src/middle/core/ir_gen.rs`                                               | `1745-1759` / `1819-1822`                                                          | Replace with an RAII guard (`generate_method_ir`, entry `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 12  | `src/middle/core/ir_gen.rs`                                               | `1858-1866` / `2026-2029`                                                          | Replace with an RAII guard (`generate_function_ir`, entry `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 13  | `src/middle/core/ir_gen.rs`                                               | `2116` / `2180`                                                                    | Replace with an RAII guard (`generate_curry_innermost_func`, entry `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 14  | `src/middle/core/ir_gen.rs`                                               | `2224-2229` / `2284-2288`                                                          | Replace with an RAII guard (`generate_curry_function_ir`, entry `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 15  | `src/middle/core/ir_gen.rs`                                               | `2768-2777` / `2820-2851`                                                          | Replace with an RAII guard (`generate_anon_binding_ir`, entry `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 16  | `src/middle/core/ir_gen.rs`                                               | `4686-4695` / `4767-4774`                                                          | Replace with an RAII guard (`generate_lambda_body_ir`, entry `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 17  | `src/middle/core/ir_gen.rs`                                               | `1987-2000`                                                                        | Extract the E3014 check into `check_register_budget()` for shared use by `1798`/`2001` after their interpretations are unified                                                                                                                                                                                                                                                                                                                                                                                                             |
| 18  | `src/middle/core/ir_gen.rs`                                               | `1798`                                                                             | Change `take_cur_locals(param_types.len())` → `take_cur_locals(self.temp_high_water)`, eliminating the inconsistent interpretation                                                                                                                                                                                                                                                                                                                                                                                                         |
| 19  | `src/middle/core/ir_gen.rs`                                               | `248-249`                                                                          | Delete the comment contract (now enforced by the type system) and replace it with a pointer to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 20  | `src/middle/lower/loops.rs`                                               | `generate_spawn_for_ir`                                                            | Call `synth::synth_closure` instead (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 21  | `src/middle/lower/expr/spawn.rs`                                          | `generate_spawn_expr_ir`                                                           | Call `synth::synth_closure` instead and remove writes/clears of shared pending fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 22  | `src/middle/lower/expr/closure.rs`                                        | `generate_lambda_expr_ir`                                                          | Read `SynthEnv` from the arguments instead of using `mem::take` on shared fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 23  | `src/middle/lower/{mod,scope}.rs`                                         | Symbol table and `NestedBodyGuard`                                                 | Delete the `closure_captures` field; use lexical `BindingLocation::Upvalue` bindings and restoration by depth (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                         |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`                  | Variable and namespace queries                                                     | Replace `closure_captures.contains_key` with a lexical-upvalue query; unify capture materialization through `capture_operand` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                         |
| 25  | `src/middle/core/ir_gen.rs` (audit-snapshot path)                         | `341` + `1942`                                                                     | ~~Add span-keyed consumption counting~~ → covered by 4.5’s `PlanId` consumption ledger (read and accounting occur together, with W1090 settlement); 7c.2 verified zero triggers, with no code changes                                                                                                                                                                                                                                                                                                                                      |
| 26  | `src/middle/lower/{mod,stmt}.rs`, semantic side `sema/{checker,types}.rs` | Definition name for `generate_method_ir` + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**landed in 7c.3**: typecheck produces mixed names by declaration `PlanId`, and lowering only reads them)                                                                                                                                                                                                                                                                                                                                                                                            |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                          | Audit snapshot `ir_gen.rs:7269-8014`                                               | Decompose into `CallArgs` + six `emit_*` functions (**landed in 7d.1**: `eb13cac`; the main function `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                                    |
| 28  | `src/middle/lower/expr/call.rs`                                           | Audit snapshot `ir_gen.rs:7838-7846`                                               | Change the “fill in 0” fallback to return the existing `E3005` (**landed in 7d.2**: `e246d6d`; the legal empty-construction zero value is retained)                                                                                                                                                                                                                                                                                                                                                                                        |
| 29  | `src/middle/lower/synth.rs`                                               | **New**                                                                            | Synthesized-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 30  | `src/middle/ir/verify.rs`                                                 | **New** (first layer of [07](07-equivalence-oracle.md))                            | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 31  | `src/middle/passes/codegen/translator.rs`                                 | Dispatch match                                                                     | Translate `Instruction::Phi` (**landed in 7b.3**: option A expands it at **block entry**—`plan_phi_edges` / `emit_phi_prologue` emit `Move` groups per predecessor, existing `JMP`s between groups skip them, and incoming-edge jumps are redirected to the group start by `(predecessor, merge-block first instruction)`; the `Phi` arm of `translate_instruction` is reduced to an unreachable E8001 defensive arm—a single return position cannot hold the multiple Moves distributed across predecessors, so reaching it fails loudly) |
| 32  | `src/middle/passes/codegen/operand.rs`                                    | `36-45` / `72-77`                                                                  | Add the `Operand::Value` resolution arm; delete the `Temp` arm (`39-45`) (**landed in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; no mapping reports E3017 with the instruction span); deletion of the `Temp` arm was first landed in 7b.1a)                                                                                                                                                                                                                                     |
| 33  | `src/middle/core/bytecode.rs`                                             | `127-554`                                                                          | **Unchanged under option A** (`Phi` does not enter bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 34  | `src/middle/core/bytecode.rs`                                             | `558` / `649` / `943-2350`                                                         | **Unchanged under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 35  | `src/middle/core/bytecode.rs`                                             | `2312`                                                                             | Correct `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 36  | `src/backends/interpreter/executor/**`                                    | —                                                                                  | **No changes under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 37  | `src/middle/lower/regalloc.rs`                                            | **New**                                                                            | Linear-scan allocator (**landed in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` handles only intervals and slots, taking liveness facts from `liveness.rs`; it returns `value_slots` and `frame_slots = named_base + max_live`; overflow returns `Budget`, which `finalize_code_body` reports as E3014)                                                                                                                                                                                                       |
| 38  | `scripts/ci/check-synth-boundary.py`                                      | **Canceled**                                                                       | The boundary-sentinel script was canceled by the user’s 2026-11-24 decision D; do not create a replacement                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 39  | `src/middle/lower/liveness.rs`                                            | **New**                                                                            | The sole implementation of block layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                             |
| 40  | `src/middle/lower/release.rs`                                             | **New**                                                                            | Value-release facts (#591): CFG liveness criterion, insertion, and jump-target renumbering; phase one covers the straight-line subset, and phase two extends it to the CFG                                                                                                                                                                                                                                                                                                                                                                 |

### Backward Compatibility: Version Number for the `.42` Format

**Verified facts**: the on-disk `.42` format **already has a version-number
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` (“YXBC”) and
`VERSION: u32 = 4`, writes them to the header (`:342-343`), and validates them when reading
(`:454-467`; a mismatch reports “unsupported bytecode version”).

**Design judgment (a direct consequence of option A)**:

- `Phi` is expanded by `translator.rs` into a Move sequence, so it **produces no new opcode**.
- The 83 constants in `opcode.rs` **do not change**, `opcode_name()` (`120`) is unchanged, and the
  decoding match (`bytecode.rs:943-2350`) is unchanged.
- The `.42` field layout **does not change**, and `VERSION` remains 4. Old `.42` files can still be
  read by the new binary, and new `.42` files can still be read by the old binary. **SSA conversion
  itself does not require a version bump.**

**The only scenario requiring a version bump is the correction of `2312 upvalue_count`** (decision
D17: fix it, and handle it with the version bump): add an `upvalue_count` field to
`BytecodeFunction` and have the encoder write it. This is a **new format field**, so bump `VERSION`
from 4 to 5. The existing version check on the reader rejects old files according to existing
behavior—.42 is a build artifact (`main.rs:671`), cross-version read compatibility is not a goal,
and the version bump requires no additional migration mechanism. Allocated but unused opcode values
(D32/D34 `Switch` / `TailCall`) are reclaimed with the version bump.

## Implementation Notes

### Batch Strategy

There are four batches. **Each item within a batch gets an independent commit, independent
criterion, and independent revert**. In the table below, “change item” refers to a number in the
preceding “Compiler Change List”.

| Batch       | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Change items                 | Criterion                                                                                                                                                               | Revert point                                                                                                                                             |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batch a** | Break multiple definitions: delete the three statement-level reclamations → replace six save/restore sites with an RAII guard → unify interpretations                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 8-10 (first) → 11-16 → 17-18 | Deleting reclamation: **C4** (behavioral equivalence + first-layer dominance invariants). RAII and interpretation unification are pure moves: **C1** snapshot zero-diff | One commit per item; `git revert` is sufficient                                                                                                          |
| **Batch b** | Switch to the SSA shape: `ir.rs` structural changes + mechanically change temporary values to produce `Operand::Value` → add the `Phi` arm to `translator.rs` (option A) → linear-scan allocator. Within the batch, follow the WBS three-level task order: 7b.1a (`Operand` variant convergence + introduction of `Instruction::Phi`, **landed**) → 7b.1b (`FunctionIR` / `BasicBlock` / type-annotation fields, **landed**) → 7b.2 (`next_temp_reg` changed to produce `Operand::Value`, **landed**) → 7b.3 (`Phi` arm in `translator.rs` + population of `BasicBlock.successors`, **landed**) → 7b.4 (linear-scan allocator + deletion of the three statement-level reclamations, in the same batch as 7a.1, **landed**) | 1-5, 7 → 31-32 → 37          | **C4**: behavioral equivalence + all-green `verify_ssa` + `.42` round-trip tests                                                                                        | The `ir.rs` changes get **one exclusive commit** (the type changes affect compilation throughout the repository and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code changes) → make `method_def_ordinals` read-only (the sentinel script was canceled by the user’s 2026-11-24 decision D)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | 20-24, 29 → 25 → 26          | **C4**: behavioral equivalence; the consumption counter must trigger zero times on the new diagnostic (otherwise, a real mismatch exists)                               | Independent commit                                                                                                                                       |
| **Batch d** | Decompose `generate_call_expr_ir` + assert against the “fill in 0” fallback (**landed**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | 27-28                        | Purely moved portion: **C1** snapshot zero-diff. Assertion portion: **C4** corpus differential + first-layer verifier                                                   | Independent commit                                                                                                                                       |

**Three dependencies whose order within a batch cannot be swapped:**

1. Batch a’s “delete reclamation” follows the `ir.rs` changes in batch b—the three statement-level
   reclamations were deleted with 7b.4 and the linear-scan allocator in the same batch, with 7a.1
   executed together—because `next_temp` must first increase monotonically for `ValueId` to have the
   semantics of “single definition” (this semantics becomes established only after 7b.2 changes
   `next_temp_reg` to produce `Value` and 7b.3 lands the `Phi` arm).
2. Batch b’s `Phi` arm must precede batch d’s decomposition—otherwise, the decomposition would copy
   the old `arg_regs` ordering assumptions verbatim into the new file.
3. Batch d must come last—it depends on the first two batches having converged the `arg_regs`
   semantics to “one independent `ValueId` per argument”.

**Position relative to RFC-039**: all four batches fall within **P7** of RFC-039. The criteria tiers
(`verify_loose` / `verify_ssa`) are established by P2. The batches are **serial**, but within batch
a there is only an ordering constraint, and no coupling, among 8-10 / 11-16 / 17-18.

### Hard Preconditions

**Precondition one: criterion baseline.** The `verify_loose` mode of the first-layer verifier in
[07](07-equivalence-oracle.md) **must first pass on the existing non-SSA IR** before batch a may
begin.

The reason: the criterion for SSA conversion is C4 (behavioral equivalence + invariants). If the
invariant verifier itself cannot pass on the existing IR before the transformation, then every
acceptance step in batches a–d lacks an executable criterion and can rely only on corpus
differentials—yet corpus differentials are **precisely insensitive** to defect classes 1/2/3 (as
demonstrated by “Alternative A” in 07). **This is a real ordering constraint.**

**Precondition two: convergence of type representations.** [03](03-type-unification.md) must
complete the convergence of `pub use ast::Type` at `ir.rs:3` and the removal of the
`From<MonoType> for IrType` bridge at `bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` would
introduce a third type-compatibility implementation.**

### Rollback Strategy

- Each change gets an independent commit, and the `git revert` granularity equals the change-item
  granularity.
- The `ir.rs` structural changes in batch b are **the only changes that cannot be rolled back
  incrementally** (type changes affect compilation throughout the repository). They must therefore
  get **an exclusive commit**, and batch a must already be green with a revertible baseline before
  them.
- **Do not use a feature flag.** The reason: adding/removing `Operand` variants cannot be isolated
  with a runtime switch; a feature flag would leave CI permanently untested on one path—repeating
  the “test wiring depends on human memory, and corruption occurs silently” failure recorded in
  RFC-039.

### Expectation Management: Net Increase of 900–1600 Lines

**This must be stated up front, or the implementation will be challenged midway for “not reducing
the line count”.**

| Item                                      | Line-count change                                                                                                                                                                 |
| ----------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Starting point                            | `ir_gen.rs` **8448**                                                                                                                                                              |
| Delete three statement-level reclamations | **−15**                                                                                                                                                                           |
| Replace six save/restore sites with RAII  | Net ±0 (the RAII guard definition is about +20 lines, while use sites drop from 22 lines to about 12)                                                                             |
| `next_temp_reg` changes                   | +5                                                                                                                                                                                |
| Decompose `generate_call_expr_ir`         | **+40–80** (signature and parameter-passing overhead for the six `emit_*` functions; this is the typical cost of a pure decomposition—**decomposition increases the line count**) |
| Span-keyed consumption counting           | +15                                                                                                                                                                               |
| Make `method_def_ordinals` read-only      | +20                                                                                                                                                                               |
| New `synth.rs`                            | +80–120                                                                                                                                                                           |
| New `verify.rs`                           | +400–600 (first layer of 07, within this article’s scope but counted separately)                                                                                                  |
| New `regalloc.rs`                         | **+500–1000** (271 lines measured, 7b.4)                                                                                                                                          |
| **Total**                                 | **`ir_gen.rs` approximately 8448 → 8600–8800; including new files, the net increase is 900–1600 lines**                                                                           |

**The early expectation of “8448 → 5000–6000” was wrong**; the measured projection produced the
opposite result. The reason must be explained:

1. **The core benefit of this article is not fewer lines; it is eliminating an entire class of
   “wrong but unreported” defects.** The six manual save/restore sites (22 lines) become about 12
   lines plus a guard type after SSA + RAII—**the number of lines is almost unchanged, but
   “forgetting to restore” changes from a possibility into a compile error**.
2. **Pure decomposition necessarily increases the line count.** Splitting the 746-line
   `generate_call_expr_ir` into seven functions repeats the signature (the function already has
   `#[allow(clippy::too_many_arguments)]`, `7268`), `&mut self` binding, and error propagation for
   each function. **“Splitting the file reduces the line count” is a misconception—it reduces
   cognitive load, not physical lines.**
3. **The new verifier and allocator are net line increases.** These two components (approximately
   900–1600 lines) are precisely **the carriers of the benefit**.

**An honest statement of the net benefit**:

> In terms of lines, this article will most likely be a **net increase**. The benefit lies in
> **verifiability**—turning “wrong but unreported” defects into invariants that fail with an error.
> If line count were used as an acceptance criterion, this article would fail; the correct
> acceptance criterion is the one defined under “Batch Strategy”.

**This phase intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see prohibition two in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is needed**—the legitimacy of the increase is established
by the separation-of-responsibilities argument: SSA conversion removes register allocation and
definition discipline from lowering into independent modules, trading increased code size for the
elimination of two classes of manual discipline—misalignment that reports no error and only produces
an incorrect value—around the six manual save/restore sites and `arg_regs` semantic reordering.

## Key Decisions and Rationale

### Three Core Decisions

**Decision one: temporary-value strategy—delete the three statement-level rollbacks so that single
definition becomes a mathematical consequence of construction.** The current rollbacks (`1954-1959`
/ `3632-3638` / `4737-4742`) exist to reuse temporary slots. Deleting them makes `next_temp`
monotonically increasing, so every temporary slot naturally has one definition point. **Manually
copied differences such as differing guards** (`3632` has a `result_reg.is_none()` guard, while the
other two do not) disappear with them. The cost is increased slot occupancy—the existing 255
upper-bound check on `temp_high_water` (`1992-2000`) provides the backstop.

**Decision two: do not perform mem2reg; perform explicit renaming only.** The rationale is given
under “Value Identification Method”: YaoXiang’s `&` / reference / ownership semantics make “which
slots can be promoted to registers” a type-system problem that requires the type representation
converged by [03](03-type-unification.md). **Implementing mem2reg before 03 is guessing.** Explicit
renaming only requires changing the return-value semantics of one `next_temp_reg` site and deleting
the three rollbacks, without touching the control flow of any lowering algorithm.

**Decision three: use option A for `Phi` (an IR-only pseudo-instruction expanded into a Move
sequence).** `executor/` and the `.42` format have **zero changes**, limiting the regression surface
to L3. The decisive reason is that a `.42` format change triggers version-number issues and a full
compatibility discussion, while A’s size cost is irrelevant in interpreted execution (the
interpreter executes Move, not Phi). The cost is that `Phi` is invisible in `dump_bytecode` (when
entering the C1/C2 phases, note that 07’s third layer compares it).

### Rejected Alternatives

**A. Decompose everything at once (perform SSA + decomposition + the `synth` boundary + allocator
simultaneously). Rejected.** This violates 07’s core principle: criteria must be tiered by category.
Mixing four batches in one PR mixes pure-move changes with C4 changes, making snapshot drift
impossible to attribute—if a snapshot changes, it is impossible to tell whether the decomposition
moved something incorrectly or SSA changed it. **Rollback granularity degrades from “change item” to
“everything.”**

**B. Split the file first, then optimize ordering. Rejected.** Splitting eliminates no root cause:
the six manual save/restore sites remain scattered across ten files, and `arg_regs` semantic
reordering still requires manual reasoning. Worse, **splitting first loses the opportunity to “build
the criterion before making changes”**—the decomposition produces a large line-level diff that mixes
into the subsequent SSA diff and invalidates review. This has the same root cause as the eight
orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78 tests that never ran):
**with the wrong order, every subsequent step accelerates from an incorrect foundation.**

**C. Introduce an intermediate SSA layer without changing the existing lowering. Rejected, but
recorded as “a third option that was once considered.”** The shape preserves `ir_gen.rs` unchanged
and adds a pass that converts its non-SSA IR into SSA IR. Its **advantage** is that lowering is
untouched and rollback is easy. **Reasons for rejection**: (1) It does not eliminate the root cause
of defect class 1—the three statement-level reclamations remain in `ir_gen.rs`, and the six
save/restore sites remain separated by 59–161 lines. A conversion pass can merge multiple
definitions into `Phi`, but **it cannot fix “an inner function’s name leaks into the outer
scope”**—that is a `cur_locals` save/restore error occurring before the IR shape, and a conversion
pass cannot see it. (2) It makes SSA a second representation—the repository already has the
cautionary example of three parallel type representations, while this project’s core lesson is that
**“boundaries exist only in human awareness”**. (3) `verify_loose` becomes a permanent burden.

**D. Keep the current implementation and only add a verifier. Rejected as the sole solution, but it
is a component of this article.** RFC-039 Alternative B reaches the same judgment: a gate can
prevent regression but cannot repair the current implementation. **However, what D can do must be
stated clearly**: D can **catch instances** of defect classes 1/2/3 (provided the verifier covers
dominance, type consistency, and inner isolation), but it cannot catch defect class 4
(`closure_captures` leakage)—that requires a cross-function liveness assertion beyond the boundary
of `verify(&ModuleIR)`. **Therefore, D and this article are not alternatives; D is a prerequisite.**

## Known Limitations and Risks

### Risks

- **Net code increase of 900–1600 lines** (new `verify.rs` / `regalloc.rs`). **This is not the
  risk**—the 2026-10-03 decision canceled line-count / size gates, and the scale issue is resolved
  through separation of responsibilities (see prohibition two in [08](08-maintenance-mechanism.md)).
  The increase is justified because it replaces two classes of manual discipline—misalignment that
  reports no error and only produces an incorrect value—around the six manual save/restore sites and
  `arg_regs` semantic reordering.
- **The “single definition” check in `verify.rs` is meaningless in the non-SSA shape**
  (`Operand::Local` allows multiple definitions)—07 already records this limitation, and
  `verify_loose` is its degraded mode before this batch.
- **Deleting statement-level reclamation changes the temporary-slot allocation pattern** (executed
  in 7b.4, in the same batch as 7a.1): after deletion, the linear-scan allocator reuses slots
  according to live intervals, so **allocation results change**—this is precisely why C4 must run
  against the full corpus; the measured 403/403 differential is empty.
- **`u8` / 255 slot upper bound**: the two corpus cases that exceeded the limit after reclamation
  was deleted (`string_ops.yx` with 354 monotonic slots, `list_comp.yx` with 323 monotonic slots)
  are compressed by the allocator to **15 / 24 frame slots**; the budget gate now reports E3014 only
  when the frame genuinely does not fit after allocation (with the function-body declaration span),
  and no longer rejects cases based on the “cumulative temporary count”.
- **Benefits must also be recorded**: turning “errors that cannot be tested” into “invariants that
  can be tested”; no backend changes (`executor/` and `.42` have zero changes); no change to
  `Instruction` semantics (all 76 → 77 variants are retained, and all 50 `translate_*` functions are
  retained); incremental delivery (each item can be reverted independently).

> **All open questions originally listed in this section have been adjudicated.** The item-by-item
> decisions are recorded in
> [RFC-039 Decision Register](../../rfc/accepted/039-compiler-architecture.md) (D1–D50). **This
> article leaves no pending items.**

## See Also

### Documents

- [RFC-039 Compiler Architecture Restructuring](../../rfc/accepted/039-compiler-architecture.md) —
  the overarching design; four-layer model, criteria tiers, P1–P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard precondition**; definition of C4
  criteria, `verify_loose` / `verify_ssa`, three criterion layers, and the snapshot tool’s immunity
  to `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard precondition**; convergence of three
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — the `Obligations` ledger; ownership of the
  `ReleasePlan` `PlanId` transformation
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — eight orphan test trees; the counterexample
  of “creating a directory first and then failing to wire it up”

### Code Locations

**IR definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` (in the scope of [03](03-type-unification.md))
- `src/middle/core/ir.rs:12-20` — 7 `Operand` variants
- `src/middle/core/ir.rs:47-533` — 76 `Instruction` variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (the feasibility basis for the
  `PlanId` scheme)
- `src/middle/core/ir.rs:689-719` — accessors such as `all_instructions`

**Defect class 1 (multiple definitions and save/restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for seven nested function-body
  entry points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — the sole table-retrieval + E3014 budget
  point (`MAX_REGISTERS = 255`), combining block splitting / slot allocation / table retrieval
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only inside `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (the sole producer of `value_slots` and
  `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level reclamation was
  deleted in 7b.4, and slots are now reused by the allocator
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — the “jump target exists” invariant in 07

**Defect class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  one clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill in 0” fallback

**Defect class 3 (span keying)** — the following are **audit-snapshot** evidence pointers (after the
4.5 key migration, the `release_plan` / `overload_resolutions` keys use `PlanId`; see
[02](02-stage-contract.md) §2, “Landed Form of Cross-Layer Contract Keys”, for current pointers;
`method_def_ordinals` was eliminated in 7c.3 under mechanism three)

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write site of
  `method_def_ordinals` (the key is the module-unqualified `"Type.method"`; **the field was deleted
  in 7c.3**, and this is audit-snapshot evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — two fields in the transport structure
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — `ReleasePlan`
  definition and production
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer transport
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
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hardcoded discards (compare `2344` /
  `2347`); old audit records, with review conclusions under “Tracking Hardcoded Discards” above (two
  real losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (bridge awaiting removal by
  [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — nine NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` upper
  bound of 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; the file contains 83 constants
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current test state**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]`, 0 `mod tests`
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, with 29 tests
  in total; `def_assign` / `local_slots` positively pin DefId and slot naming, with no IR
  structural-invariant validation
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — four references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the last test in the file; the file totals 1,209 lines /
  23 `#[test]` functions)

**Engineering configuration**

- `Cargo.toml:37-39` — dev-dependencies are only `criterion` / `proptest`; `[dependencies]` contains
  no regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans the `/rfc/draft`
  directory; this article is not under that directory and is referenced by RFC-039 and this
  directory’s index

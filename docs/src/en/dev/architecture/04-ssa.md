# SSA-ification of the Intermediate Representation

> **Companion design document.** This document is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, acceptance-criteria tiers, and execution-phase ordering are defined in the main
> body of RFC-039; the role of each companion document is described in the
> [index for this directory](index.md).

## Positioning and Scope

This document addresses construction discipline for IR construction at the L3 layer and proposes a
“single definition for every value” construction method for `src/middle/core/ir_gen.rs` (8,448
lines). **The goal is not to introduce a new instruction set, but to eliminate three classes of
discipline defects that produce no errors when they fail**:

1. Six hand-written register save/restore sites separated by dozens of lines;
2. Semantic reordering of shared `arg_regs` across six branches inside `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This document is responsible for: changes to the IR shape (`Operand` / `Instruction`),
temporary-value allocation discipline, explicit cross-layer contracts, decomposition of
call-expression dispatch, and integration of the IR static verifier.

This document is not responsible for: convergence of type representations
([03](03-type-unification.md)), stage contracts and the obligation ledger
([02](02-stage-contract.md)), definition of equivalence criteria and their gates
([07](07-equivalence-oracle.md)), the frontend paradigm ([05](05-frontend-paradigm.md)), or cleanup
of dead code and placeholder designs ([06](06-cleanup-inventory.md)). This document repeatedly cites
conclusions from those documents without re-arguing them.

**The criterion category** is executed according to **C4 (IR shape changes)** in
[07 Equivalence Criteria](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, not byte-for-byte equality of IR snapshots. SSA-ification necessarily changes the IR
shape; forcing snapshot equality would induce the team to weaken the criteria, which is precisely
the trap recorded in 07.

**Its position in the RFC-039 phase sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, accepted through behavioral equivalence plus a green `verify_ssa`). The
implementation batch numbers used in this document (batches a–d) are distinct from the ordering
within P7: the former are this document’s batching strategy, while the latter are RFC-039’s global
phases.

## Feasibility Premises

**Verified facts.** The IR already possesses **all structural prerequisites** needed to construct
SSA form:

| SSA prerequisite                | Current repository state                                                                                        | Location                                                               |
| ------------------------------- | --------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Explicit CFG                    | `BasicBlock { label, instructions, successors }`                                                                | `BasicBlock` in `src/middle/ir/ir.rs`                                  |
| Explicit entry block            | `FunctionBody::Code { blocks, entry, locals }`                                                                  | `FunctionBody` in `src/middle/ir/ir.rs`                                |
| Scope-nesting information       | `LocalSlot::scope_depth` (“0 = function-parameter layer, used to disambiguate shadowed names in nested scopes”) | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Three-address form              | 76 variants, 54 with `dst: Operand`, 3 with `dst: Option<Operand>`                                              | `Instruction` in `src/middle/ir/ir.rs`                                 |
| Span on every instruction       | Every variant has a `span: Span` field                                                                          | Same as above                                                          |
| Annotatable value types         | `LocalSlot::ty: MonoType`                                                                                       | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Upper-bound check on slot count | Slot-table extraction and the E3014 budget gate share a single point (`MAX_REGISTERS = 255`)                    | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4 onward) |

**Without these prerequisites, the cost estimates in this document would be completely different.**

**The two decisive points are the following:**

**First, SSA-ification is not a new capability; it removes a capability dependency.** In the current
implementation, temporary slots are **deliberately designed to be defined multiple
times**—`generate_function_ir` and `generate_block_ir` in `src/middle/lower/stmt.rs`, and
`generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs`, explicitly roll `next_temp` back in
three places. The first step of SSA-ification is to **delete these three rollback sites** and make
`next_temp` increase monotonically. After deletion, **every temporary slot naturally has exactly one
definition site**—single definition changes from “a rule that must be checked” to “a mathematical
consequence of the construction method.” Batch a only consolidated the save/restore surface (see
“Defect Class 1”); the three rollback sites were removed together with 7b.4 in batch b (the
allocator took over slot reuse) on 2026-11-22.

**Second, the slot-count upper bound is a hard check, and deleting the rollbacks briefly caused the
slot count to become unmanageable (resolved in 7b.4).** The budget gate in
`src/middle/lower/scope.rs` reports E3014 when the count exceeds 255. After removing the three
reclamation sites and running the full corpus, two corpus cases crossed the limit and triggered
E3014—`src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; the peak slot counts for the
remaining corpus rose from 51 to 211. **After 7b.4 landed**, the linear-scan allocator reuses slots
by live interval, and the two corpus cases measured **15 / 24 frame slots** (344 / 304 values),
while the remaining 403/403 cases were behaviorally equivalent; from that point onward, E3014 means
only “frame slots after allocation exceed 255.”

**The combined meaning of these two points is:** lowering already maintains all the bookkeeping
information required for SSA, but merely **reclaims** that information; 7b.4 makes the allocator
responsible for slot reuse and deletes the reclamation. The main workload of SSA-ification lies in
decomposing `generate_call_expr_ir` and making cross-layer contracts explicit, not in building IR
expressive power.

### Prerequisite: Unification of Type Representations

**Verified fact.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`, and `LocalSlot::ty`
(`ir.rs:656`) uses `MonoType`. A third representation exists on the serialization side, `ir::Type`,
connected by the bridge in `impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **two type representations coexist in the IR, and one of them directly `pub use`s
the AST type.**

SSA-ification must add a `Phi` variant, record a type for every SSA value (for the verifier’s “type
consistency” invariant in 07), and determine whether the types of two predecessors at a CFG join are
compatible. **If type representations have not been unified, SSA will require a separate
type-compatibility check for each representation**—and the third representation will grow
accordingly.

This is not a question of “which should be done first”; it is a question of **which order would
produce three sets of type-compatibility logic**.
[03 Type Representation Unification](03-type-unification.md) must first complete the convergence of
`pub use ast::Type` at `ir.rs:3` and remove the bridge at `bytecode.rs:2353`. Item 6 in the change
list explicitly records that `ir.rs:3` is **not changed by this document**.

## Current State: Four Classes of Defect

`ir_gen.rs` is not a file that is “ugly but works.” It is a file that **bets correctness on human
line-by-line review**:

- The file contains **0 `#[cfg(test)]` and 0 `mod tests`** (measured).
- `src/middle/core/tests/mod.rs` declares the `bytecode` / `def_assign` / `local_slots` modules,
  with 29 tests in total. `def_assign.rs` and `local_slots.rs` **positively** cover ir_gen’s DefId
  allocation and local-slot naming at the sentinel level. All four references to ir_gen in
  `bytecode.rs` (`421` / `423` / `1028` / `1173`) are **negative assertions**—“ir_gen does not
  produce,” “ir_gen also does not construct,” and “ir_gen’s frontend does not construct the
  corresponding IR.”

In other words, ir_gen has 29 sentinel-level tests pinning local behavior, but **no IR
structural-invariant validation** (dominance, single definition, jump targets, type
consistency)—none of the three modules declared in `middle/core/tests/mod.rs` makes positive
assertions about the overall IR shape.

This file also happens to contain several classes of defects that **compile successfully, pass every
check, and let the program run, but merely produce incorrect values**. Their common property is:
**failure produces no error**.

This is where the highest risk lies. The issue is not “the function is too long” or “the naming is
confusing,” but rather that **there is no machine-executable enforcement mechanism for the file’s
core invariants**.

The contract “save before generating a nested function body and restore afterward, otherwise names
from the inner function leak into the outer function” is enforced by the type system:
`NestedBodyGuard` in `src/middle/lower/scope.rs` exclusively holds `&mut` access to the generator,
and frame capture and restoration each have exactly one implementation (see “Defect Class 1”).

**Why adding a verifier alone is not enough**: a verifier can **catch** these defects, but it cannot
catch **their causes**. The cause is not “someone overlooked them while reviewing,” but rather:

> **The current IR shape itself permits a slot to be defined multiple times, and ir_gen’s
> temporary-register allocator actively depends on this property.**

The concrete evidence is three statement-level register reclamation sites (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`)—at the end of each statement, they **roll `next_temp` back** to
the greater of “the last named slot ⋈ `temp_floor`”
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot is **written repeatedly within the same function body**, and both the
number of writes and their order and live intervals are determined entirely by one manual decision:
**when to roll back**.

Under this shape, “single definition” is not a rule that can be introduced incrementally; it
**directly conflicts with the register-allocation strategy**. Therefore, SSA-ification is not merely
adding a check to existing code; it is **replacing the allocation strategy that depends on multiple
definitions**. The good news is that the replacement cost is low—see “Feasibility Premises” above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (the Three Reclamation Sites Removed in 7b.4)

**Verified fact.** There are seven entry points that require save/restore when entering a nested
function body. Batch a (7a.2) consolidated them into one RAII guard: `NestedBodyGuard<'a>` in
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

- Frame capture occurs only in the two constructors (`enter` / `enter_decl`), and restoration occurs
  only in `Drop`; the guard exclusively holds `&mut` access to the generator for its lifetime, so no
  second `&mut` is available in the scope, and `?`/early return always restores through `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`. From 7b.4 onward,
  `next_temp_reg` only maintains the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was deleted with the three reclamation sites).
- `enter_decl` does not roll back the three counters: after a function body or method body returns
  to the module-initialization flow, subsequent definitions continue from the child body’s final
  value number. This is the constraint for C1’s zero-drift snapshot and the meaning of “the
  declaration surface rolls back only the table.”

**Unified Accounting and a Single Budget Point (from 7b.4 onward)**: `finalize_code_body` in
`src/middle/lower/scope.rs` is the sole slot-table extraction and budget point—it extracts the table
using `frame_slots = named_base + max_live`, reports E3014 with the function-body span when out of
range, and defines `MAX_REGISTERS = 255` in exactly one place in the repository. All six
function-body shapes (function / method / lambda / anonymous binding / intermediate curry layer /
innermost curry layer) are finalized through it, so there is no second definition of “how many slots
a function body should have.”

**The three statement-level reclamation sites were deleted (implemented together in 7a.1/7b.4 on
2026-11-22)**: the reclamation had been hand-copied in `generate_function_ir` / `generate_block_ir`
(with a `result_reg.is_none()` guard) / `generate_lambda_body_ir`; after the allocator took over
slot reuse, reclamation degenerated into an identity operation, so even the guard, the `temp_floor`
/ `saved_temp_floor` bookkeeping, and the loop-entry/exit bookkeeping in `loops.rs` were deleted.
Module init / top-level statements still use the old monotonic-slot path with `value_mode=false`
(the allocator is not run), and their slot numbers/table lengths shift with the number of named
slots in function bodies (three snapshots measured; behavioral equivalence is covered by 403/403).

**Consequences (current shape)**: the guard exclusively holds `&mut`, restoration has only one
implementation in `Drop`, and there is no writable location where a restore can be missed; the
temporary-slot dependency on “one slot defined multiple times” has disappeared along with the
reclamation—value slots are reused by the linear-scan allocator according to live intervals, giving
the `verify_ssa` single-definition criterion a construction-side foundation.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified fact (audit-time wording; current locations have been synchronized with the batch-c
split).** `generate_call_expr_ir` now resides in `src/middle/lower/expr/call.rs` (split out of
`src/middle/core/ir_gen.rs`, which no longer exists) and is a single function. Its signature accepts
`func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span` /
`call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is the
decision-consumption key from RFC-039 D20). Multiple branches internally share the same
`Vec<Operand>` and perform **semantic rewrites** (the line numbers below refer to the audit-time
version; after the split, use symbol names to locate them):

| Line        | Semantics                                                                                                                                                    |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `7395`      | Namespace call: flatten by `slots`, then recollect—named arguments are reordered                                                                             |
| `7724`      | Struct construction: unwrap `final_args` slot by slot, then recollect—fields are reordered                                                                   |
| `7835-7848` | Function call: named arguments are reordered; `7838-7846` **adds a new register with value 0** for each missing slot (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—clone before emitting instructions                                                                        |

The source form of the four reorderings:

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

The comment at `7835-7848` states: “Uncovered slots: remain absent so that the type-checking stage
reports E1010. For runtime safety, fill with 0 (the normal path never reaches here).”

**The current state of named arguments (after narrowing in 4.9.9)**: before reordering, named
arguments are first bound according to the **declaration-time formal-parameter name table**—using
the shared criterion `arg_binding::bind_args_to_params`. On the IR side, the name table is obtained
through `lookup_param_info`, sourced from this unit’s `fn_param_names`, the cross-unit method
candidate group (`method_param_info`, queried by the qualified name in `method_dispatch_name`), and
the module export surface. Cross-unit method arms without overload resolution do not carry named
arguments (the old behavior silently discarded them; this known gap is recorded in 09, 4.9.9 →
4.9.10). The “fill with 0” behavior in the table above remains a runtime safety net for positional
arguments and fallback arms; the normal path cannot reach it.

**This design has two kinds of risk**:

1. **Misalignment produces no error, only an incorrect value.** Each of the six branches
   independently determines the final order of `arg_regs`, so an incorrect ordering assumption in
   any one branch will not panic.
2. **Normalized snapshots are immune to this defect.** 07 already records this limitation: after the
   snapshot tool renames temporary values by “first-occurrence order,” “the third argument should
   have used the fifth register” is identical in the snapshot. **This class of defect does not even
   have the snapshot criterion at the C4 stage.**

**Additional verification: the struct-construction path has no duplicate-slot guard during
reordering.** `final_args` at `7724` is populated by “placing positional arguments first and
overwriting them with named arguments by field name,” and **there is no duplicate-slot check such as
`slots[idx].is_some()` before overwriting** (unlike the namespace path at `7381`)—when a named
argument silently replaces a positional argument, there is no panic or diagnostic. Moreover, the
**argument evaluation order** (source order) and the final `arg_regs` order (field-declaration
order) diverge here. **The assertions in 7d.2 cover only the three “missing-slot” cases, not the
“duplicate-slot” case**—a named argument in struct construction can still silently overwrite a
positional argument (this branch is reachable only when “type checking has reported an error but IR
is still generated”; the shared criterion rule ③ on the type-checking side, `bind_record_ctor_args`,
already rejects it with E1111). This gap is recorded in the “7d Legacy” section of
[09](09-execution-wbs.md) and is not closed with 7d.

### Defect Class 3: Silent Failure of Span-Keyed Cross-Layer Contracts (**eliminated**, 2026-10-13 / RFC-039 D20, WBS 4.5)

**Verified fact (at audit time).** The repository has **two** span-keyed cross-layer contracts:

| Contract               | Declaration                                                                                                                         | Production                                                                                                                   | Transmission                                                                                  | Consumption                                                                                                                 |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                           | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (statement identity from dispatching `walk_stmt`)       | `typecheck/types.rs:38` ← passed through by `checker.rs` ← `ir_gen.rs:360` (cloned read site) | `ir_gen.rs:3103` (`ReleasePlan::consume`, the sole entry point; settlement-completed marker `:1095`)                        |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger in one object, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only passes it through and merges) | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held in an `ir_gen.rs` field            | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement-completed marker `:1097`) |

The shape at audit time (`ir_gen.rs:1942`, **now nonexistent**):

```rust
// NLL Release: insert a Drop instruction at statement boundaries
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

`if let Some`—**if the lookup fails, it simply fails: there is no else branch, no assertion, and no
counter**. If either side computes spans differently → **the Drop instruction silently disappears,
with zero errors**. The Drop sequence of refinement types is the core carrier of this project’s
ownership semantics (`ownership.rs:26-32` describes the “NLL precise release plan”), and its
lowering was once silent.

The same shape at `7420` / `7493` (`if let Some(mangled) = self.overload_resolutions.get(span)`)
causes overload resolution to fall back to the default binding.

**Disposition (implemented in 4.5)**: both keys were changed to `PlanId` structural identities, and
consumption **records accounting on a hit** (the read and accounting occur in the same call). A
nonempty difference is reported at the sole settlement point as an **E-level `W1090`**—“not found”
is no longer silent. See [02](02-stage-contract.md) §2, “Landing Form of Cross-Layer Contract Keys,”
for the landing form and criteria; the line numbers here (`1942` / `7420` / `7493`) are retained as
audit-time evidence and are not current-state pointers.

> **`method_def_ordinals` is not span-keyed (eliminated in 7c.3).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the traversal order of
> definitions matching `base_name`. Its risk was **different**: definition-order dependency—if
> generation order differed from type-checking registration order, the same function name could
> resolve to a different target. See mechanism three under “Additional Mechanisms for Span-Keyed
> Problems” for the landing form: definition names are produced once by type checking based on
> declaration identity, and lowering only reads them.

### Defect Class 4: Implicit spawn/lambda Handshake (eliminated in 7c.1)

**Eliminated.** spawn and spawn-for previously required callers to write `pending_env_vars` /
`pending_env_names` first, after which a synthesized Lambda would consume them; closure bodies
separately relied on `closure_captures` to determine whether a variable read an upvalue. Three
fields placed correctness in the hands of call order and manual cleanup: a nested synthesized
closure could mistake an outer local slot with the same name for a captured value, and an early
return from closure-body generation could leak capture state into subsequent unrelated lowering.

7c.1 converged synthesized AST onto `middle/lower/synth.rs`, replacing the three shared fields with
an explicit `SynthEnv`, and registered named captures as lexical upvalues. On exit from a nested
frame, the state is restored according to symbol-table depth, and error paths no longer leave
capture state behind. See “The `synth.rs` Boundary” for the resulting structure.

### What SSA Will Not Solve (Stated Explicitly)

| Problem                                                               | Location                                                                                                                                                  | Why SSA Does Not Solve It                                                                                                                                                                                                              |
| --------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Complexity of `compile_pattern`                                       | `ir_gen.rs:5390-5687`, **298 lines**, recursively invokes itself 4 times (`5473` / `5504` / `5619` / `5640`), external call site `5270`                   | The dispatch complexity of pattern matching (union payload / tuple / struct / literal / nested) is **intrinsic to the algorithm**. SSA only turns guards into `Phi`; it does not reduce the number of guards                           |
| Complexity of `eval_const_expr`                                       | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                                   | Constant-folding expression coverage is unrelated to SSA                                                                                                                                                                               |
| Span-keyed failure (**eliminated**)                                   | At audit time: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`)—after 4.5, `PlanId` keys + mandatory settlement                          | **SSA does not touch this layer at all** (the conclusion is unchanged). It was independently resolved by the obligation-ledger mechanism in [02](02-stage-contract.md); see mechanism two under “Handling of Span-Keyed Problems”      |
| Number of `Instruction` variants                                      | 75 (the `Instruction` enum in `ir.rs`; includes the `Phi` introduced in 7b.1a)                                                                            | SSA adds `Phi`, for a **net change of +1** (already implemented). Variants map to bytecode opcodes or are degraded to NOP; they do not decrease because of SSA; under方案 A, `Phi` is an IR-only pseudo-instruction and adds no opcode |
| Definition-order dependency in `method_def_ordinals` (**eliminated**) | At audit time: `ir_gen.rs:224` / `369` / `1692-1702`; see mechanism three under “Additional Mechanisms for Span-Keyed Problems” for the 7c.3 landing form | Similar to span keying but with a different cause; definition names are now produced by type checking based on declaration identity, and lowering only reads them                                                                      |

## Target Design

### Definition of the SSA Form

**Design judgment.** The target form is as follows.

#### How the `Operand` Variants Change

The `Operand` enum in `ir.rs` has five variants. **Repository-wide measurements** (hit counts summed
by file using `git grep -c`, covering all of `src/` including tests; construction-point counts refer
to value-position constructions):

| Variant             | Repository-wide measurement                                                                                                                                                                         | Disposition                                                                                       |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| `Const(ConstValue)` | 35 files / 148 hits                                                                                                                                                                                 | **Retained**, unchanged                                                                           |
| `Value(ValueId)`    | 7 files / 26 hits; when introduced in 7b.1a there were **0 production construction sites**, and from 7b.2 onward `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)   | **Retained** (introduced in 7b.1a)                                                                |
| `Local(usize)`      | 29 files / 417 hits                                                                                                                                                                                 | **Retained, but its semantics are split** (see below)                                             |
| `Arg(usize)`        | 8 files / 11 hits                                                                                                                                                                                   | **Retained** as the implicit definition at function entry (parameters are definitions in block 0) |
| `Global(usize)`     | 16 files / 26 hits                                                                                                                                                                                  | **Retained**, unchanged                                                                           |
| `Temp(usize)`       | **0 construction sites** (the handling arm exists only in `codegen/operand.rs` in `OperandResolver::to_reg` and `is_register`, and is removed with the variant)                                     | **Removed** (dead variant, 7b.1a)                                                                 |
| `Label(usize)`      | **0 construction sites**                                                                                                                                                                            | **Removed** (dead variant, 7b.1a)                                                                 |
| `Register(u8)`      | **0 construction sites** (the comment at the original variant declaration said “Added for codegen,” but codegen uses the `codegen/operand.rs` `OperandResolver` and does not construct the variant) | **Removed** (dead variant, 7b.1a)                                                                 |

`Local(usize)` is split into two variants because it currently **carries two mutually exclusive
semantics** simultaneously—“the storage location of a named variable” (which may be written multiple
times) and “a compiler temporary register” (which should be written only once):

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA value: densely numbered within a function, with a single definition
    Value(ValueId),
    /// Storage slot for a named local variable: addressable, multiple definitions allowed (non-SSA portion)
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` is a new `u32` type (`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`),
densely numbered within a function, **monotonically increasing and never rolled back**. The split
and `ValueId` were implemented in 7b.1a (`Operand` enum in `src/middle/ir/ir.rs`); the production
side (`next_temp_reg` changed to produce `Operand::Value`) was implemented in 7b.2 (see “Production
Form” under “Value Identification Method”).

#### `Phi` as a New `Instruction` Variant

```rust
/// Join point: each predecessor basic block provides one definition of this value
/// incoming is ordered by predecessor block label in ascending order (guaranteed at construction for normalization)
Phi {
    dst: Operand,                                  // must be Operand::Value
    incoming: Vec<(usize, Operand)>,               // (predecessor label, value from that predecessor)
    span: Span,
},
```

Three construction constraints (see the first layer of [07](07-equivalence-oracle.md)):

1. `incoming.len() == the number of predecessors of this block`.
2. The label set of `incoming` == the label set of all blocks in `blocks` whose `successors` contain
   this block’s label.
3. All `incoming` values have the same `MonoType` (**depends on the type representations in 03
   having been unified**).

**Landing status of `verify_ssa` (the first three constraints were completed in 7b.1b)**:
constraints 1 and 2 require the value table and block-level CFG, and were implemented in **7b.1b**
as the two criteria “block-level predecessor count” and “predecessor label set.” The predecessor set
is inferred from `BasicBlock.successors` (`block_predecessors` in `src/middle/ir/verify.rs`); a
count mismatch reports only the count, while a set mismatch reports the set, so the same defect is
not reported twice. The per-input type-consistency constraint for constraint 3 was implemented at
the same time. Values are taken from the value table at `values[v].ty`, **reusing the existing
`types_compatible`** (no third type-compatibility check was introduced; convergence of the type
representations in 03 remains “Prerequisite Two (hard)”; `ValueInfo::ty` will still be `MonoType`
when that occurs). All three criteria use the violation category `InvariantKind::PhiConsistency`.

**Three forms for which a type is unavailable (explicitly recorded, never silently allowed)**: an
empty value table ⇒ no basis for judgment exists (the constant shape of module init / top-level
statements, the `value_mode=false` path); a nonempty value table with an out-of-range `ValueId` ⇒
report a violation; a non-`Value` operand (`Const` / `Local` / `Arg` / `Global`) ⇒ no value-table
type source exists, so no judgment is made.

**Measured prerequisite (fulfilled in 7b.3)**: before 7b.3, every production construction of
`BasicBlock.successors` in the repository used `Vec::new()` (block-level predecessors were always
empty, so the predecessor-count and predecessor-set criteria were initially handled by synthetic
fixtures). **From 7b.3 onward, block-level `successors` are populated for real** by
`partition_blocks` in `src/middle/ir/ir.rs` at every production construction site (all six in
`lower` plus the one synthetic constructor body in codegen use this sole entry point; lowering
products include loop/branch blocks with multiple blocks, double edges, and back edges). The
predecessor-count and predecessor-set criteria therefore have data on real IR—direct tests on real
lowering products pin down this registration-consumption loop. Production construction sites for
`Phi` remain at 0 (the production side belongs to a later batch), and will be directly constrained
by these criteria when implemented.

7b.1a only introduced the variant: there were 0 lowering production construction sites (still 0;
production belongs to a later batch). The consumption side in `translator.rs` was **implemented in
7b.3**: under方案 A, it is expanded at block entry into a sequence of `Move` instructions (the group
is placed at the start of the join block, existing `JMP` instructions skip between groups, and
incoming-edge jumps are redirected to the group start according to the predecessor). The `Phi` arm
of `translate_instruction` is an unreachable E8001 defensive arm (`executor` never sees `Phi`).

**Handling of the `3632-3638` guard issue**: the reclamation in the current `generate_block_ir` has
an `if result_reg.is_none()` guard (the comment at `3626-3631` explains that this is the
operand-position block of an expression, and the outer scope may hold sibling argument temporaries
that live across blocks). After SSA-ification, this guard is **no longer needed**—because temporary
values are no longer rolled back, sibling arguments that live across blocks retain their own
`ValueId` and cannot be affected by rollback. **This is a place where SSA-ification can genuinely
simplify the code, rather than merely rename things.**

#### Value Identification Method

**Design judgment**: do not perform mem2reg, do not introduce virtual-register numbering, and
**perform explicit renaming only**. The reasons are:

- YaoXiang’s `&` / reference / ownership semantics make “which slots are eligible for mem2reg” a
  **type-system problem**, not a CFG problem. It has been verified that `ir.rs`’s
  `LocalSlot::ty: MonoType` carries complete type information, but deciding “is this `MonoType`
  eligible for mem2reg” requires the unified type representation from 03 and coordination with
  refinement-type rules. **Doing mem2reg before 03 is guessing.**
- Explicit renaming only requires changing the return-value semantics of `next_temp_reg()` in one
  place (`next_temp_reg` in `src/middle/lower/scope.rs`) and deleting the three rollback sites; **it
  does not touch the control flow of any lowering algorithm**.

Value-table form (**implemented in 7b.1b**): `FunctionBody::Code` gains `values: Vec<ValueInfo>`,
where

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (inherited from the eliminated named slot); None means a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // Label of the basic block containing the definition
}
```

The accessors have the same shape as existing accessors (`impl FunctionIR` in
`src/middle/ir/ir.rs`): `values()` is read-only and returns an empty table on TypeDecl (mirroring
`locals()`); `values_mut()` is mutable and panics on TypeDecl (mirroring `blocks_mut()`).

**Production form (implemented in 7b.2)**: `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` in the current function body’s value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The itemized landing form is:

- **Counter isolation**: `ValueId` is issued by an independent counter, `next_value: u32`. It starts
  at 0 for each function body, increases monotonically, and is never rolled back; `NestedBodyGuard`
  saves and restores it together with the value table (one set per function body); the three
  statement-level reclamation sites only roll back `next_temp` (slots) and do not touch
  `next_value`; each curry layer resets it (one `FunctionIR` per layer). Module init / top-level
  statements have no value table—when `value_mode=false`, `next_temp_reg` degrades to the old
  `Local` slot allocation, leaving the init sequence unchanged.
- **Source of `ty`** (only information already available to lowering; no new type decision engine is
  introduced): literals use `ConstValue::mono_type()` (the constant-type mapping is converged with
  the verifier’s mapping into a single source); variables/calls use the type-checking result and
  bound-function return type obtained at the `generate_expr_ir` entry point;
  comparison/logical/string-family/forward-propagation forms are filled in at function-body
  finalization according to instruction semantics. When unavailable, it becomes an **explicit
  unknown `MonoType::TypeRef("?")`** (no silent `Int(64)` placeholder; `LocalSlot.ty` is never
  read). Across 232 snapshots, 9,425 values contained 7,080 real types and 2,345 explicit unknowns
  (24.9%); the unknowns are concentrated in call/field/index/container-construction forms.
- **`defining_block`**: takes the current block label at generation time; **block splitting was
  implemented in 7b.3** (a real lowering `while` body consists of multiple blocks), but the field
  still takes the generation-time `cur_block_label` (currently always 0), so it does not yet match
  the real defining block. When 232 snapshots were regenerated in 7b.4, this field was not changed
  (the `@block` values in the `values` section did not drift); correction must occur in the same
  batch as regeneration of the `values` section and is **explicitly handed over to the `Phi`
  production batch**.
- **`debug_name`**: always `None` (named variables remain `Local` and do not move into the value
  table).
- **Indexing**: `value_slots: Vec<usize>` (index = `ValueId`) has the same indexing as `values` and
  records the value → frame-slot mapping. From 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`); codegen’s `OperandResolver` only consumes it and does not
  allocate.

`values` and `locals` coexist: `locals` carries addressable named variables (which may be defined
multiple times), while `values` carries single-definition SSA values. **The presence of `locals`
does not violate SSA**—it is precisely the “storage” portion outside SSA (LLVM’s alloca model).

**Division of responsibility with `LocalSlot::origin`**: the two are **different dimensions** and
must not be conflated—`LocalSlot::origin` (the **slot identity** field introduced on the origin side
in 2.1.4, recording the generation `FrameId` to which the slot belongs) answers “which frame owns
this slot,” while `ValueInfo.defining_block` answers “in which basic block is this SSA value
defined?” Value identity belongs to `ValueInfo`, and slot identity belongs to `LocalSlot::origin`;
7b.1b only added the value table and **did not change `LocalSlot::origin`** (measured as no change).

#### Change-Size Estimate

| Item                                                                | Estimate                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Modify `next_temp_reg`                                              | ~15 lines                             | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Delete three statement-level reclamation sites                      | −15 lines                             | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Consolidate six save/restore sites into RAII                        | Net ±0 lines                          | See “Item-by-Item Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| `ir.rs` structural changes                                          | +120–180 lines                        | `ValueId` / `Phi` / `ValueInfo` / value table; **the first two landed before 7b.1b, and the latter two in 7b.1b** (measured: `src/middle/ir/ir.rs` 7b.1a +37/−3, 7b.1b +36/−0 ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` 7b.1a +63/−14, 7b.1b +162/−13 ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Add `Phi` arm to `translator.rs`                                    | +25–40 lines (pending 7b.3)           | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `executor/`                                                         | **Zero changes**                      | Under方案 A, `Phi` is an IR-only pseudo-instruction expanded into a Move sequence in `translator.rs` and does not enter bytecode (Decision Three)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| Change call sites that produce temporary values as `Operand::Value` | Mechanical replacement (pending 7b.2) | **Measured** (counts summed by file using `git grep -c`, covering all of `src/` including tests): `Operand::Local(` occurs 415 times across 28 files, including 332 times across 14 files in `src/middle/lower/`; the production point for temporary values is the single `next_temp_reg`. **7b.2 measurements (baseline-revision retest and net landing volume)**: 140 `next_temp_reg()` call sites across 14 files, a `result_reg: usize` parameter chain of 35 functions plus 3 `Option<usize>` result positions, and 342 `Operand::Local(` occurrences in `src/middle/lower/`; the commit added +23,319/−12,495 lines across `src/`, of which regenerating 232 IR snapshots accounted for +21,866/−11,950, while source code and tests netted +1,453/−545 (mechanical replacement, normalize rendering, mono projection, and six direct tests; also including five error-code artifacts added with the commit) |

### Item-by-Item Disposition Table

| Defect class                                                     | Eliminated by SSA?            | Disposition                                                                                                                                                                                                                                                                                                                                                                                                               | Criterion                                                                                                       |
| ---------------------------------------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **1. Multiple definitions and manual save/restore**              | **Yes (resolved in 7b.4)**    | The seven nested-function-body entry points are consolidated into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and the counters), turning “forgot to restore” into a compile error; the three statement-level reclamation sites were deleted with 7b.4 (the allocator reuses slots by live interval), and temporary values no longer occupy `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose`/`verify_ssa`                                     |
| **1b. Inconsistent accounting**                                  | **Yes (implemented)**         | Unified under `finalize_code_body` in `src/middle/lower/scope.rs`: the table is extracted using `frame_slots`, and the E3014 budget check shares that point and includes the function-body span; all six function-body shapes are covered; `MAX_REGISTERS` is defined in one place in the repository                                                                                                                      | Corpus differential + zero-drift snapshots                                                                      |
| **1c. Criteria for the three statement-level reclamation sites** | **Yes (implemented in 7b.4)** | The three reclamation sites, the `result_reg.is_none()` guard in `generate_block_ir`, and the `temp_floor` bookkeeping were deleted; slot reuse is now handled by the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                                     | C4: behavioral equivalence (403/403) + invariants                                                               |
| **2. Semantic reordering of `arg_regs`**                         | **Partially**                 | SSA turns “using the wrong register” into “using the wrong value ID,” which dominance checks can catch, but **the reordering logic itself remains**. Actual elimination depends on function decomposition—each of the six branches performs its own `push`, while ownership of `arg_regs` remains at the top of the function                                                                                              | First-layer dominance invariant (immune to snapshots)                                                           |
| **3. Span-keyed failure**                                        | **No**                        | SSA does not touch it. See “Additional Mechanisms for Span-Keyed Problems”                                                                                                                                                                                                                                                                                                                                                | 07’s `test_release_plan_spans_consumed`                                                                         |
| **4. Implicit ordering dependency**                              | **No**                        | See “The `synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                             | Guaranteed by code structure and review; the original gate script was canceled by user decision D on 2026-11-24 |
| `compile_pattern`, 298 lines                                     | No                            | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                             | —                                                                                                               |
| `eval_const_expr`, 191 lines                                     | No                            | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                             | —                                                                                                               |
| 75 `Instruction` variants                                        | No (+1, implemented)          | `Phi` was introduced in 7b.1a; under方案 A it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                                         | —                                                                                                               |

### Register Allocator: Custom Implementation or Existing Crate?

**Verified facts (decisive)**:

1. `Operand::Register(u8)` has **0 construction sites in the entire repository**—the variant is no
   longer in the `Operand` enum in `ir.rs` (removed in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper bound of 255 (exceeding it
   reports E3014); `Operand::Value` is resolved by the allocator introduced in 7b.4 through
   `value_slots` to a frame slot (`>255` reports E3014; a missing mapping reports E3017 with the
   instruction span).
3. The output of `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50
   `translate_*` functions distributed across `101-1558`) is
   `BytecodeInstruction::new(opcode, operands)`, with opcodes from `src/backends/common/opcode.rs`
   (83 constants).
4. `src/backends/interpreter/executor/ops/` is the family of interpreter opcode dispatchers.

**Conclusion**: the so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Evaluation of three approaches**:

| Approach                                           | Assessment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| -------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `regalloc` / `regalloc2` (from the rustc lineage)  | **Not adopted.** Both take rustc’s `Function` trait plus its MIR `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would have to implement the complete trait (CFG, liveness, spill slots, scratch), requiring **500+ lines of adapter code for zero benefit**—because there is no real register file to color. Moreover, rustc itself only performs linear scanning at this point (when `enable-llvm` is disabled)                                                                                                         |
| `graph-alloc` family                               | **Not adopted.** The same reasoning applies, and the API is less stable                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| **Custom linear scan (simplified Chaitin-Briggs)** | **Adopted (implemented in 7b.4).** What YaoXiang actually needs is to map every `ValueId` to a non-conflicting `u8` stack slot according to its live interval (the `OperandResolver` already has a `u8` contract and E3014 upper bound). Implement `src/middle/lower/regalloc.rs`: block-level `successors` backward dataflow, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`; exceeding the bound returns `Budget`, and `finalize_code_body` reports E3014 with the declaration span |

**Landing measurements (7b.4)**: the two corpus cases that previously exceeded the limit (354 / 323
monotonic slots) use **15 / 24 frame slots** after allocation (344 / 304 values), while the
remaining 403/403 cases are behaviorally equivalent; from that point onward, E3014 means only “frame
slots after allocation exceed 255.” Block-level layout and liveness facts were extracted into
`src/middle/lower/liveness.rs` (shared by value-slot allocation and value-release facts), with
back-edge forms exposed through the `wrapped` set. **The `Phi` production batch must first retest
`defining_block`** (listed with back-edge forms as a prerequisite). **Overflow handling**: the
`u8`/255 limit is still handled as an error by the budget gate—this document does not solve “a large
function does not have enough registers” (a downstream consequence of `compile_pattern` recursion
depth).

`Cargo.toml:37-39` lists only `criterion` / `proptest` as dev-dependencies; `[dependencies]`
contains no regalloc / petgraph / graphlib—introducing any crate would create a new dependency
surface.

### Value Release Facts (#591)

**Definition used here**: `Instruction::Drop { src: Operand::Value(v) }` means “the IR will not read
this value again,” not “the object is destroyed at this instant.” AOT consumes it according to its
own ownership model (RC records one fewer owner; the scalar path remains a NOP); the interpreter’s
`DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so this fact has no effect
on VM corpus behavior.

**Release-point criteria** (`plan_value_releases` in `src/middle/lower/release.rs`, emitted **before
slot allocation**):

- After the value’s last use within the block;
- And the value **does not live beyond this block** (`v ∉ live_out[b]`)—a `Phi`’s `incoming` is
  recorded in the predecessor’s `live_out`, so it is not treated as a use within the join block;
- A `Ret` value escapes through the return and cannot be inserted after the terminating instruction,
  so none is emitted when the anchor is the terminating instruction;
- For back edges/use-before-def (`Liveness::wrapped`), no release is emitted for the entire
  value—linear “last use” is not the last use on every path, and early release is a silent D-class
  wrong-value defect.

**Conservative boundaries where nothing is emitted**: values with no users (dead definitions);
values used only as a `Phi` incoming value (use at the predecessor exit and no use point in the
successor block, so a safe landing point would require edge splitting); `wrapped`.

**Insertion order**: `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (inserts
`Drop`, recompiles the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using old-to-new flattened
indices, and rebuilds blocks via `partition_blocks`) → `allocate_value_slots`. Insertion precedes
allocation because `Drop` is an ordinary use (`use_operands` includes `src`), so liveness intervals
and the backend see the same facts. After insertion, jump targets must be recompiled because the
target is the **absolute flattened index within the function** (the coordinate contract of
`partition_blocks`).

**Landing measurements (#591 phase two)**: across 232 snapshots, `Drop vN` increased from 1,802 to
2,737 (including 899 entries across 67 multi-block functions); `locals_total` did not change (no
frame-slot increase); the corpus differential was empty at 412/412.

### Decomposition of `generate_call_expr_ir` (implemented in 7d.1)

Before decomposition, this was a single 920-line function (746 lines at audit time; 920 lines after
moving into `middle/lower/expr/call.rs`) responsible for six call forms. The landing form is:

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

**Two corrections to the premises of the old sketch**: ① The original design assumed that “SSA has
reduced `arg_regs` to one `ValueId` per argument, and the six branches only push without
reordering”—this premise does not hold in the current tree. C1 requires order preservation, so the
landing implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`) and places all of them in `CallArgs`, rather than scattering them across
branches. ② The original names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` /
`emit_method_call` do not match the six landed names; the table above is authoritative.

**Inlined copies consolidated** (eliminated during the split rather than moved unchanged):
positional-argument evaluation 5→1, named-argument insertion into slots 2→1, reconstruction in slot
order 2→1, and positional/named index conversion 4→1.

**Assertion of “fill with 0” in 7d.2**: the three equivalent `unwrap_or_else` branches that emitted
`Load 0` now return the existing `E3005` (`ErrorCodeDefinition::ir_internal_error`), carried by
`CallArgs::require_complete_slots` (not the sketch’s `fill_missing`); the **only retained** zero
value is the field of the empty construction `Pair(Int)()`, which is legal zero initialization under
SPEC §4.3; the corpus `generic_constructor.yx` asserts `z.first == 0`.

**Criteria**: the purely moved portion has a C1 snapshot zero-diff and byte-for-byte-identical
output for all 412 corpus cases; the assertion portion uses C4 (four new direct test cases, red with
the old implementation and green with the new one).

### Function-Valuing of Local Lambda Bindings (#599 implemented)

`f = (x: Int) => x + 1` is a **function-value binding**: the static type of the name is
`Fn{parameters, return position}`, and the call site performs an indirect call through the function
value. The landing form (the Assign arm in `src/middle/lower/stmt.rs` and
`src/middle/lower/expr/closure.rs`) is:

- The lambda body is still lifted into a named function; recursive and static-call forms remain
  unchanged;
- The lifted function’s return position takes the **tail-value type of the function body** (RFC-010a
  rule ①: the value of a function body = its tail expression). An unannotated lambda previously
  always recorded `Void`, contradicting the `Ret` of an `Int` tail; when a consistent and
  determinate tail type cannot be obtained, it remains `Void` rather than guessing;
- The binding point emits `MakeClosure` into that binding’s local slot and registers
  `Fn{parameters, return position}` in `local_fn_value_types` (`src/middle/lower/mod.rs`);
- The `Var` arm of `expr_value_type` uses this fact while sema’s local types remain unconverged; the
  callee value of `CallDyn` is therefore a concrete function-value type—AOT checks parameters and
  return position item by item, and the value table does not record an unconverged type;
- The call site changes from a by-name `Call` to `CallDyn` (`is_static_fn_name` treats a local
  binding as a value).

**Boundary**: a local lambda binding with an `Fn` annotation remains a static `Call` (the return
position is provided by the annotation). Partial implementation headers
(`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`) have different call-argument positions and
lifted-function parameter positions; a static `Call` ignores extra positions, while converting it to
a function value would change the call contract, so this is outside the scope of this criterion.

**Criterion**: `src/middle/ir/tests/local_lambda_value.rs` directly verifies the lifted function’s
return position, the `MakeClosure` landing point, and the types at both ends of `CallDyn` (direct
call / passed as an argument / nested call / rebinding inside a lambda body); the corpus snapshot
`tests/yaoxiang/01-syntax/functions/lambdas.yx` was regenerated in the same commit, and the same
source in both VM execution modes is asserted to succeed in
`src/middle/lower/expr/tests/closure.rs`.

### Completing Closure-Body Types for Returned Closures (#600 implemented)

The return closure in `make: () -> ((Int) -> Int) = () => (x) => x + 1` previously had two type
gaps: the value type of the closure body’s (`closure_0`) final expression was explicitly unknown
(`TypeRef("?")`), and the `MakeClosure` destination in the curry wrapper layer
(`make: () -> (Int) -> Int = { (x) => x + 1 }`) was likewise unknown. AOT rejects a position with
either “closure-body value type is explicitly unknown” or “unsupported type,” so `make()(2)` could
not generate usable IR. The root cause is that sema’s `local_var_types` is keyed by **name**, and
inferred parameters often stop at type variables; lowering itself knows the declared parameter types
(annotations / the inner Fn in the return position / sema’s lambda result type), but does not use
them for `Var` reads in the body.

Landing form (`src/middle/lower/scope.rs`, `expr/closure.rs`, `stmt.rs`, `curry.rs`):

- **In-frame parameter-slot types** (`frame_slot_types`, slot number → `MonoType`): after
  `register_local`, the parameters of all six function-body shapes register their declared types;
  only **real sources** (author annotation / same-position declaration / sema’s lambda result type)
  are registered, and the `Int(64)` placeholder serves only frame layout and is not written to the
  value table. Frame boundaries are saved and restored as a whole by `NestedBodyGuard`.
- **Upvalue-capture value types** (`frame_upvalue_types`, upvalue index → `MonoType`): environment
  operands at the closure-creation site (value-table type / outer-frame parameter-slot type /
  constant / global-slot declaration type) are finalized before `MakeClosure`, giving the body’s
  `LoadUpvalue` a type fact; captures that remain untyped retain an explicit unknown.
- **`Var` arm of `expr_value_type`**: sema is authoritative once converged; otherwise, the type
  ledger for the current frame is queried by **binding position** (slot number / upvalue index), so
  shadowing with the same name does not mix types; it then falls back to #599’s local function-value
  table and sema’s unconverged types. If no type can be obtained, it becomes an explicit unknown
  rather than a guess.
- **Curry-wrapper return value**: the `MakeClosure` destination type = the next layer’s signature.
  The parameter table is provided by `curry_layer_param_types` (derived from the same source as the
  next layer’s `FunctionIR` `params`), and the return position is provided by
  `MonoType::from(layer.return_type)`, so the value-table type agrees item by item with the next
  layer’s real signature, and the callee value of `CallDyn` can be checked.

**Boundary**: closures that capture outer values remain within AOT phase 2’s rejection surface
(environment pointers); this item only supplies IR type facts. The **result type of calls inside a
closure body** still belongs to sema’s call-site fact (the #593 surface); parameters with neither an
annotation nor a declaration source (such as the free parameters of an unannotated local lambda)
still receive an explicit unknown, and placeholders are not treated as types.

**Criterion**: `src/middle/ir/tests/returned_closure_body.rs` directly verifies the value type of
the closure body’s tail `Ret`, the function-value type of the `MakeClosure` destination, and the
types at both ends of `CallDyn` (parenthesized return / curry chain / two-layer return / captured
function parameter); `src/middle/lower/expr/tests/closure.rs` asserts consistent behavior for four
forms in both Embedded and Standard execution modes; snapshot drift (`paren_return_fn`,
`curry_value_fix`, `closure*`, `generics/*`, `imports`, and 15 others) was regenerated in the same
commit and manually checked item by item: only explicit unknowns were filled in with types from
existing sources, and no instructions were changed.

### The `synth.rs` Boundary: Turning Implicit Callbacks into an Explicit Synthesized-AST Boundary

**Landing form**: `src/middle/lower/synth.rs` is the only module in L3/L4 production code permitted
to construct `ast::Expr` / `ast::Stmt` / `ast::Type`. Pattern matching, read-only queries, and test
fixtures are not synthesis. All current production synthesis sites—the Lambda/Stmt for spawn and the
Lambda for spawn-for—go through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field, and AST helpers
do not pretend to consume it. It contains runtime environment operands and named-capture names,
which the caller explicitly passes to `generate_expr_ir_with_env` alongside the synthesized node:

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

- spawn and spawn-for construct `SynthEnv` and explicitly pass it into lowering alongside the
  synthesized Lambda; they no longer prewrite `pending_env_vars` / `pending_env_names`. The total
  environment-slot count is derived from `env_vars.len()`, and named upvalues are offset from the
  length of the anonymous prefix; as a result, the anonymous iteration value in spawn-for, outer
  captures, and parameters each occupy their intended positions.
- Ordinary lambdas complete the environment using the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawns are traversed within the same collector, and
  generator variables and nested parameters are excluded by lexical scope.
- The closure body registers `SynthEnv` as a `BindingLocation::Upvalue` in the existing symbol
  table. Variable reads and namespace-shadowing queries share this lexical binding and no longer
  read `closure_captures`.
- A nested closure first reads the outer upvalue through `capture_operand`, then passes the value to
  the inner environment; an outer local slot with the same name is never mistaken for a captured
  value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates it to that depth on exit
  (including early return through `?`), so capture bindings do not remain in later unrelated
  lowering.
- Sema’s expression-body function check parameterizes the existing inputs with
  `body_stmts + expression_body + span`, directly calls `check_expr`, and reuses tail validation
  instead of synthesizing a Block/Stmt/Expr; there is no reverse dependency from sema to
  middle/lower and no additional architectural exception.
- SpawnFromList shares the `env + [anonymous item]` argument layout in Embedded and Standard and
  injects upvalues using the same environment. The anonymous iteration value is fixed at env[0],
  named captures are read after the anonymous prefix, and parameters begin after the entire
  environment.
- The dual-runtime behavior tests explicitly invoke main() and, inside spawn-for tasks, separately
  assert the no-capture item value and the item-plus-outer-capture case; the no-capture form also
  covers the regression restored in 74febd1f. IR assertions and actual execution are recorded
  separately, and zero drift across the 403 existing corpus cases does not pretend to provide
  behavioral coverage for this form.

**Criterion**: D22’s AST-synthesis boundary is guaranteed by the code structure—L3/L4 production
code constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in `src/middle/lower/synth.rs`; pattern
matching, read-only queries, and test fixtures are not synthesis, and synthesis sites outside
`synth.rs` are rejected through review. The original `scripts/ci/check-synth-boundary.py` and the CI
`synth-boundary` job were deleted by user decision D on 2026-11-24, and the automatic scanning gate
is no longer maintained: heuristic token scanning cannot cover arbitrary legal use / alias /
re-export forms (after successive gap-filling, it was still bypassed by `pub type` re-exports), so
the maintenance cost exceeds the benefit.

D1/D2: `SynthEnv` and `BindingLocation` are both new internal types introduced in this batch, not
reuse of existing types. The former centralizes the production-side environment operands, named
items, and slot derivation into one explicit parameter; the latter elevates the original
`SymbolEntry.local_idx` into a discriminable Local/Upvalue location. The alternatives—continuing to
pass three shared fields (which cannot prevent nested overwrite and erroneous residue), or passing
only `Vec<Operand>` (which cannot express the correspondence between the anonymous prefix and named
captures)—were both rejected for correctness reasons. The new concepts are not synonymous with
existing AST or consumption-ledger concepts and require neither import aliases nor conversion
tables.

### Handling of Span-Keyed Problems (the Parts SSA Cannot Solve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism One: Consumption-Coverage Assertion (mandatory and lowest cost; superseded by a stronger
form on 2026-10-13).** 07 defined `test_release_plan_spans_consumed` (now settled by `PlanId`). This
document originally proposed making it a **runtime counter** rather than merely a test; the landed
form is stronger—a **consumption ledger (`ConsumptionLedger<K>`) + a single settlement point
(E-level `W1090`)**—without adding a diagnostic code or relying on an internal ir_gen counter to
prove itself:

```rust
// Near ir_gen.rs:341
// Record how many plans typecheck passed in
self.release_plan_total = type_result.release_plan.drops.len();
// On every hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: NLL release plan was not consumed by IR */);
//   }
```

**Why this works**: a `drop()` instruction is runtime-observable for a non-`ref` local (due to
destructor side effects), but **“a value that should have been dropped was not dropped” does not
necessarily crash immediately under YaoXiang’s current value semantics + Arc/Rc model**—which is
exactly why it was silent. Counting turns “silent” into “detectable.”

**Mechanism Two: Change Span Keys to `DefId` or Explicit Plan IDs (**implemented on 2026-10-13**:
RFC-039 D20 / WBS 4.5 implements this mechanism as a `PlanId(u32)` structural-identity key +
mandatory consumption settlement; see [02](02-stage-contract.md) §2, “Landing Form of Cross-Layer
Contract Keys”).** The fundamental fix is to **stop using Span as a key**. `Span` is a source
location and can drift due to macro expansion, `include`, and multi-file merging. `FunctionIR`
already has a `def: Option<DefId>` field (`ir.rs:677`), showing that DefId is available at the IR
layer. **Design judgment**: introduce `PlanId(u32)` for `ReleasePlan` and `overload_resolutions`,
allocated by ownership / overload resolution when producing the plan and matched by `PlanId` when IR
consumes it. **This belongs to the obligation ledger (`Obligations`) in 02 and should be implemented
together with [02](02-stage-contract.md), not in this document.**

**Mechanism Three: Definition-Order Dependency in `method_def_ordinals` (independent small item,
**implemented on 2026-11-25**).** The field was originally a `HashMap<String, usize>` whose key was
the unqualified `"{type_name}.{method_name}"`; it assigned mixed `#N` names according to definition
traversal order. If type-checking registration order and lowering definition order differed, the
same method name could resolve to a different target. **Landing form**: type checking **produces
once**, at the same point where it registers overload candidates, a
`method_def_ir_names: HashMap<PlanId, String>` (bare names or mixed `#N` names), and passes it to IR
generation through `TypeCheckResult`. The key is the **`PlanId` of the method declaration
statement** (an AST structural identity, the same form as D20)—`DefId` is not yet allocated when
type checking runs, because it is allocated at the end of lowering in `assign_defs`. Lowering reads
only the name according to declaration identity, and **a miss fails loudly with E3005** (it does not
fall back to the bare name, because that would disguise “the definition name and call name do not
come from the same source” as a runnable program). The mutable counter and its write site were
deleted, so definition names no longer have a second derivation path.

### Tracking Hardcoded Discards

`impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`) originally had three
hardcoded discards; after the 7e review, there are **two real losses + one false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                                |
| -------------------------- | -------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Real loss**: the closure-upvalue slot count becomes zero after a `.42` round trip; persisted with v5 (7e.1)                                                                                                                                                                                                                    |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive**: the field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030 records `Throw` as reserved at the bytecode layer, and RFC-036 rejects in-process catch boundaries) ⇒ there is no “lost data”; it is a dead field. It is not persisted and was **deleted (6753bbe, P10 S6.1)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Real loss**: the global table (names + types) becomes zero after a round trip; persisted with v5 (7e.3), with the function signature also using `MonoType` (7e.4)                                                                                                                                                              |

**Criterion (Decision D52)**: an empty table with no producer is not lost data; it is a dead
path—the same criterion as D32. Only a table with a producer whose container is not persisted
constitutes data loss, so `2312` / `2341` were included in P7 batch e (7e); `2315` is not persisted
and, as a dead field, was **deleted with P10 S6.1 (6753bbe)** (`THROW` remains a separate pending
decision). A single version bump covers the two real losses (`VERSION` 4→5, D17); `.42` is a build
artifact, and cross-version compatibility is not a goal.

**A third format distortion in the same 7e batch**: the `.42` type-number table is irreversible and
has number collisions—`Int(64)` and `Float(32)` are both `9`, and `Float(64)` reads back as
`TypeRef("_")`. The number table was changed to be reversible and collision-free (7e.4), and the
writer now rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Knock-on Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                                          |
| ------------------------------------------------------------------------- | --------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| Add `ValueId(u32)` type                                                   | File header (`ValueId` definition)            | New (**implemented in 7b.1a**)                                                                                  |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**implemented in 7b.1a**)                                                       |
| Add `Phi` variant to `Instruction`                                        | End of the `Instruction` enum (`Phi` variant) | **+1 variant** (**implemented in 7b.1a**; the enum now has 75 variants)                                         |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | +1 field (**implemented in 7b.1b**)                                                                             |
| Add `ValueInfo` struct                                                    | `ValueInfo`                                   | New (**implemented in 7b.1b**)                                                                                  |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**implemented in 7b.1b**, with the same shape as existing accessors) |

The `pub use ...ast::Type` at the file header is **not changed by this document**—it belongs to the
scope of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **single unified type**
after convergence.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                        | Location                              | Nature                                                                                                           |
| ----------------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use a “runtime expansion into Move” strategy | `127-554` (currently **66** variants) | +1 or +0 variants (see below)                                                                                    |
| Add `Phi` arm to `opcode()`                                                   | `558`                                 | Mandatory (the `BytecodeInstr` match is exhaustive)                                                              |
| Add `Phi` arm to `size()`                                                     | `649`                                 | Mandatory                                                                                                        |
| Add `Phi` arm to the `From<BytecodeFile>` decoding match                      | `943-2350`                            | Mandatory                                                                                                        |
| Fix `upvalue_count: 0`                                                        | `2312`                                | Addressed as a side change in this document (in-memory format; persistence requires a `VERSION` bump, see below) |

**The bytecode form of `Phi` requires a design decision**. Two options (**design judgment: recommend
A**, for the reasons under “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded in `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the start of the block,
  selecting by predecessor block index. **No opcode is added**, and the `.42` format is unchanged.
  The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode plus predecessor-index encoding, and have the interpreter maintain register
  versions during jumps. **This requires changing the `executor/` state model + the `.42` format +
  the version number.** The only benefit is size.

The decisive reason for choosing A is that changing the `.42` format triggers version-number issues
and a full compatibility discussion, while **A’s size cost is irrelevant in interpreted execution**
(the executed instructions are Moves, not Phis).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*` functions distributed across `101-1558`)

| Change                                                            | Location                                                                                                                         | Nature                                                                                               |
| ----------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                                      | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add arm                                                                                              |
| Translation arm for `Instruction::Phi`                            | Within the dispatch match, before `Free`(533)                                                                                    | New branch, expanded into a Move sequence (方案 A)                                                   |
| Keep the existing nine NOP degradations **in the same positions** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as nine instructions**: `655-657` covers two variants, and `658-660` covers four variants |

**SSA-ification does not reduce the number of NOPs.** These nine degradations reflect gaps between
the IR’s expressive power and the bytecode’s; SSA-ification does not touch them.

#### `src/backends/interpreter/executor/`

Under方案 A, `executor/` requires **no changes**—`Phi` disappears during the `translator.rs` stage
and is never visible to the interpreter. **This is the second decisive reason for choosing A.**

`BytecodeInstr::Switch` has an active implementation at `executor/ops/control.rs:90`, but **no
`Switch` / `BrTable` / `JumpTable` variant exists in `ir.rs`** (all three names have zero hits in
`ir.rs`)—this is a **reverse gap**: the bytecode layer contains instructions the IR layer cannot
produce. It does not affect this document, but it is recorded here because it shows that “IR →
bytecode” is not surjective.

The dispatch match at `executor/debug.rs:194` likewise requires no changes (under方案 A there is no
new opcode).

### Compiler Change List

**File by file and function by function.** All line numbers are the **starting points** of changes
(verified by measurement):

| No. | File                                                                      | Location                                                                           | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --- | ------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `src/middle/ir/ir.rs`                                                     | `Operand` enum definition                                                          | Add/remove `Operand` variants (**implemented in 7b.1a**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 2   | `src/middle/ir/ir.rs`                                                     | End of the `Instruction` enum (`Phi` variant)                                      | Add `Instruction::Phi` (**implemented in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 3   | `src/middle/ir/ir.rs`                                                     | `FunctionBody::Code`                                                               | Add `values` (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 4   | `src/middle/ir/ir.rs`                                                     | `ValueInfo`                                                                        | Add `ValueInfo` (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 5   | `src/middle/ir/ir.rs`                                                     | `values()` / `values_mut()` accessors                                              | Add accessors (**implemented in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 6   | `src/middle/ir/ir.rs`                                                     | `pub use ast::Type`                                                                | **Do not change `pub use ast::Type`** (scope of [03](03-type-unification.md); recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 7   | `src/middle/core/ir_gen.rs`                                               | `884-891` `next_temp_reg`                                                          | Return `Operand::Value`; increase monotonically without rollback (**implemented in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; add an independent `next_value` counter starting at 0 for each function body; the three statement-level reclamation sites only roll back `next_temp` and do not touch it)                                                                                                                                                                                                      |
| 8   | `src/middle/core/ir_gen.rs`                                               | `1954-1959`                                                                        | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 9   | `src/middle/core/ir_gen.rs`                                               | `3632-3638`                                                                        | **Delete** statement-level reclamation (including the `result_reg.is_none()` guard)                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 10  | `src/middle/core/ir_gen.rs`                                               | `4737-4742`                                                                        | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 11  | `src/middle/core/ir_gen.rs`                                               | `1745-1759` / `1819-1822`                                                          | Replace with an RAII guard (`generate_method_ir`, entry `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 12  | `src/middle/core/ir_gen.rs`                                               | `1858-1866` / `2026-2029`                                                          | Replace with an RAII guard (`generate_function_ir`, entry `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 13  | `src/middle/core/ir_gen.rs`                                               | `2116` / `2180`                                                                    | Replace with an RAII guard (`generate_curry_innermost_func`, entry `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 14  | `src/middle/core/ir_gen.rs`                                               | `2224-2229` / `2284-2288`                                                          | Replace with an RAII guard (`generate_curry_function_ir`, entry `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 15  | `src/middle/core/ir_gen.rs`                                               | `2768-2777` / `2820-2851`                                                          | Replace with an RAII guard (`generate_anon_binding_ir`, entry `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 16  | `src/middle/core/ir_gen.rs`                                               | `4686-4695` / `4767-4774`                                                          | Replace with an RAII guard (`generate_lambda_body_ir`, entry `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 17  | `src/middle/core/ir_gen.rs`                                               | `1987-2000`                                                                        | Extract the E3014 check into `check_register_budget()`, shared by `1798`/`2001` after their accounting is unified                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 18  | `src/middle/core/ir_gen.rs`                                               | `1798`                                                                             | Change `take_cur_locals(param_types.len())` → `take_cur_locals(self.temp_high_water)`, eliminating inconsistent accounting                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 19  | `src/middle/core/ir_gen.rs`                                               | `248-249`                                                                          | Delete the contract comment (now enforced by the type system) and replace it with an explanation pointing to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 20  | `src/middle/lower/loops.rs`                                               | `generate_spawn_for_ir`                                                            | Change to call `synth::synth_closure` (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 21  | `src/middle/lower/expr/spawn.rs`                                          | `generate_spawn_expr_ir`                                                           | Change to call `synth::synth_closure` and remove writes/clears of shared pending fields (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 22  | `src/middle/lower/expr/closure.rs`                                        | `generate_lambda_expr_ir`                                                          | Read `SynthEnv` from the input instead of `mem::take`-ing shared fields (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 23  | `src/middle/lower/{mod,scope}.rs`                                         | Symbol table and `NestedBodyGuard`                                                 | Delete the `closure_captures` field; replace it with `BindingLocation::Upvalue` lexical binding and restoration by depth (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                           |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`                  | Variable and namespace queries                                                     | Replace `closure_captures.contains_key` with a lexical-upvalue lookup; unify capture materialization through `capture_operand` (**implemented in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                     |
| 25  | `src/middle/core/ir_gen.rs` (audit-time path)                             | `341` + `1942`                                                                     | ~~Add span-keyed consumption counting~~ → covered by the 4.5 `PlanId` consumption ledger (read and accounting in one operation, settlement W1090); verified with zero triggers in 7c.2, with no code changes                                                                                                                                                                                                                                                                                                                                                 |
| 26  | `src/middle/lower/{mod,stmt}.rs`, semantic-side `sema/{checker,types}.rs` | Definition name for `generate_method_ir` + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**implemented in 7c.3**: type checking produces the mixed name by declaration `PlanId`, and lowering only reads it)                                                                                                                                                                                                                                                                                                                                                                                                    |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                          | Audit-time `ir_gen.rs:7269-8014`                                                   | Decompose into `CallArgs` + six `emit_*` functions (**implemented in 7d.1**: `eb13cac`; the main function at `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                                              |
| 28  | `src/middle/lower/expr/call.rs`                                           | Audit-time `ir_gen.rs:7838-7846`                                                   | Change the “fill with 0” fallback to return the existing `E3005` (**implemented in 7d.2**: `e246d6d`; legal empty-construction zero values are retained)                                                                                                                                                                                                                                                                                                                                                                                                     |
| 29  | `src/middle/lower/synth.rs`                                               | **New**                                                                            | Synthesized-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 30  | `src/middle/ir/verify.rs`                                                 | **New** (first layer of [07](07-equivalence-oracle.md))                            | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 31  | `src/middle/passes/codegen/translator.rs`                                 | Dispatch match                                                                     | Translate `Instruction::Phi` (**implemented in 7b.3**: under方案 A, expansion occurs **at block entry**—`plan_phi_edges` / `emit_phi_prologue` emit a Move group per predecessor, existing `JMP` instructions skip between groups, and incoming-edge jumps are redirected to the group start according to `(predecessor, join-block first instruction)`; the `Phi` arm of `translate_instruction` is reduced to an unreachable E8001 defensive arm—a single return position cannot hold multiple predecessor-distributed Moves, so reaching it fails loudly) |
| 32  | `src/middle/passes/codegen/operand.rs`                                    | `36-45` / `72-77`                                                                  | Add the `Operand::Value` resolution arm; delete the `Temp` arm (`39-45`) (**implemented in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; a missing mapping reports E3017 with the instruction span); deletion of the `Temp` arm landed earlier in 7b.1a)                                                                                                                                                                                                                                             |
| 33  | `src/middle/core/bytecode.rs`                                             | `127-554`                                                                          | **Unchanged under方案 A** (`Phi` does not enter bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 34  | `src/middle/core/bytecode.rs`                                             | `558` / `649` / `943-2350`                                                         | **Unchanged under方案 A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 35  | `src/middle/core/bytecode.rs`                                             | `2312`                                                                             | Fix `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 36  | `src/backends/interpreter/executor/**`                                    | —                                                                                  | **Zero changes under方案 A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 37  | `src/middle/lower/regalloc.rs`                                            | **New**                                                                            | Linear-scan allocator (**implemented in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` only handles intervals and slots, with liveness facts obtained from `liveness.rs`; returns `value_slots` and `frame_slots = named_base + max_live`; exceeding the bound returns `Budget`, and `finalize_code_body` reports E3014 with the declaration span)                                                                                                                                                                                |
| 38  | `scripts/ci/check-synth-boundary.py`                                      | **Cancel**                                                                         | The boundary sentinel script was canceled by user decision D on 2026-11-24; no replacement is created                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 39  | `src/middle/lower/liveness.rs`                                            | **New**                                                                            | Sole implementation of block-level layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                                             |
| 40  | `src/middle/lower/release.rs`                                             | **New**                                                                            | Value-release facts (#591): CFG liveness criteria, insertion, and jump-target recompilation; phase one covers the straight-line subset, and phase two extends it to the CFG                                                                                                                                                                                                                                                                                                                                                                                  |

### Backward Compatibility: Versioning the `.42` Format

**Verified fact**: the on-disk `.42` format **already has a versioning
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` (“YXBC”) and
`VERSION: u32 = 4`, writes them to the header (`:342-343`), and validates them when reading
(`:454-467`; a mismatch reports “unsupported bytecode version”).

**Design judgment (a direct consequence of方案 A)**:

- `Phi` is expanded into a Move sequence in the `translator.rs` stage and **produces no new
  opcode**.
- The 83 constants in `opcode.rs` have **zero changes**, `opcode_name()` (`120`) is unchanged, and
  the decoding match (`bytecode.rs:943-2350`) is unchanged.
- The field layout of the `.42` format has **zero changes**, and `VERSION` remains 4. Old `.42`
  files can still be read by the new binary, and new `.42` files can still be read by the old
  binary. **SSA-ification itself does not require a version bump.**

**The only scenario that requires a version bump is the fix to `2312 upvalue_count`** (Decision D17:
fix it, and handle it together with the version bump): add an `upvalue_count` field to
`BytecodeFunction` and have the encoder write it. This is **a new field in the format**, so
`VERSION` is raised from 4 to 5. The existing reader-side version check rejects old files according
to existing behavior—`.42` is a build artifact (`main.rs:671`), and cross-version read compatibility
is not a goal, so the version bump needs no additional migration mechanism. Allocated but unused
opcode values (D32/D34’s `Switch` / `TailCall`) are reclaimed together with the version bump.

## Implementation Essentials

### Batch Strategy

There are four batches. **Every item within a batch has an independent commit, independent criteria,
and an independent revert**. In the table below, “change items” refer to the numbers in the
preceding “Compiler Change List.”

| Batch       | Contents                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Change items                 | Criteria                                                                                                                                                              | Rollback point                                                                                                                                                |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batch a** | Break multiple definitions: delete the three statement-level reclamation sites → replace six save/restore sites with an RAII guard → unify accounting                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | 8-10 (first) → 11-16 → 17-18 | Deleting reclamation: **C4** (behavioral equivalence + first-layer dominance invariant). RAII and accounting unification are pure movement: **C1** snapshot zero-diff | One commit per item; `git revert` rolls it back                                                                                                               |
| **Batch b** | Switch to SSA form: structural changes to `ir.rs` + mechanically change temporary-value production to `Operand::Value` → add the `Phi` arm to `translator.rs` (方案 A) → linear-scan allocator. Within the batch, follow the WBS’s three-level task order: 7b.1a (`Operand` variant convergence + introduction of the `Instruction::Phi` variant, **implemented**) → 7b.1b (`FunctionIR` / `BasicBlock` / type-annotation fields, **implemented**) → 7b.2 (change `next_temp_reg` to produce `Operand::Value`, **implemented**) → 7b.3 (add the `Phi` arm to `translator.rs` + populate `BasicBlock.successors`, **implemented**) → 7b.4 (linear-scan allocator + delete the three statement-level reclamation sites, together with 7a.1, **implemented**) | 1-5, 7 → 31-32 → 37          | **C4**: behavioral equivalence + all of `verify_ssa` green + `.42` round-trip tests                                                                                   | The `ir.rs` changes **occupy one commit exclusively** (the type changes affect compilation throughout the repository and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code changes) → make `method_def_ordinals` read-only (the sentinel script was canceled by user decision D on 2026-11-24)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | 20-24, 29 → 25 → 26          | **C4**: behavioral equivalence; the consumption counter must have zero triggers on the new diagnostic (otherwise, a real mismatch exists)                             | Independent commit                                                                                                                                            |
| **Batch d** | Decompose `generate_call_expr_ir` + make the “fill with 0” fallback an assertion (**implemented**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 27-28                        | Purely moved portion: **C1** snapshot zero-diff. Assertion portion: **C4** corpus differential + first-layer verifier                                                 | Independent commit                                                                                                                                            |

**Three dependencies whose order within the batches cannot be changed:**

1. Batch a’s “delete reclamation” comes after the `ir.rs` changes in batch b (the three
   statement-level reclamation sites were removed together with 7b.4 and the linear-scan allocator,
   and 7a.1 was performed in the same batch)—first make `next_temp` increase monotonically, so that
   `ValueId` has the semantic basis for “single definition” (this semantics takes effect after
   `next_temp_reg` starts producing `Value` in 7b.2 and the `Phi` arm lands in 7b.3).
2. Batch b’s `Phi` arm must precede batch d’s decomposition—otherwise, the decomposition would move
   the old `arg_regs` ordering assumptions into the new file unchanged.
3. Batch d must come last—it depends on the previous two batches having reduced `arg_regs` semantics
   to “one independent `ValueId` per argument.”

**Position relative to RFC-039**: all four batches fall within **P7** of RFC-039, and the criterion
tiers (`verify_loose` / `verify_ssa`) are established by P2. The batches are **serial**, but within
batch a there are only ordering constraints and no coupling among 8-10 / 11-16 / 17-18.

### Preconditions (Hard)

**Precondition One: Criteria Baseline.** The `verify_loose` mode of the first-layer verifier in
[07](07-equivalence-oracle.md) **must first run green on the existing non-SSA IR** before batch a
may begin.

Reason: the criterion for SSA-ification is C4 (behavioral equivalence + invariants). If the
invariant verifier itself cannot run green on the existing IR before the refactoring, then every
acceptance step in batches a–d lacks an executable criterion and can rely only on corpus
differentials—yet corpus differentials are **precisely insensitive** to defect classes 1/2/3 (as
argued under “Alternative A” in 07). **This is a real ordering constraint.**

**Precondition Two: Type-Representation Convergence.** [03](03-type-unification.md) must complete
the convergence of `pub use ast::Type` at `ir.rs:3` and remove the `From<MonoType> for IrType`
bridge at `bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` introduces a third set of
type-compatibility checks.**

### Rollback Strategy

- Each change is one independent commit, and `git revert` granularity equals change-item
  granularity.
- The `ir.rs` structural changes in batch b are the **only part that cannot be rolled back
  incrementally** (type changes affect compilation throughout the repository). Therefore, they must
  **occupy one commit exclusively**, and batch a must already be green and have a revertible
  baseline before that commit.
- **Do not use a feature flag.** Reason: adding/removing `Operand` variants cannot be isolated by a
  runtime switch; a feature flag would cause CI to stop testing the other path over the long
  term—repeating exactly the “test wiring depends on human memory, and corruption happens silently”
  failure recorded in RFC-039.

### Expectation Management: Net Increase of 900–1,600 Lines

**This must be stated up front, or the work will be questioned midway for “not reducing the line
count.”**

| Item                                           | Line-count change                                                                                                                                                                              |
| ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Starting point                                 | `ir_gen.rs` **8,448**                                                                                                                                                                          |
| Delete three statement-level reclamation sites | **−15**                                                                                                                                                                                        |
| Replace six save/restore sites with RAII       | Net ±0 (the RAII guard definition is about +20 lines, while the use sites fall from 22 lines to about 12)                                                                                      |
| Modify `next_temp_reg`                         | +5                                                                                                                                                                                             |
| Decompose `generate_call_expr_ir`              | **+40–80** (the signatures and parameter-passing overhead of the six `emit_*` functions; this is the typical cost of a pure-movement decomposition—**decomposition increases the line count**) |
| Span-keyed consumption counting                | +15                                                                                                                                                                                            |
| Make `method_def_ordinals` read-only           | +20                                                                                                                                                                                            |
| New `synth.rs` file                            | +80–120                                                                                                                                                                                        |
| New `verify.rs` file                           | +400–600 (the first layer of 07 is within this document’s scope but counted separately)                                                                                                        |
| New `regalloc.rs` file                         | **+500–1,000** (measured at 271 lines in 7b.4)                                                                                                                                                 |
| **Total**                                      | **`ir_gen.rs` grows from about 8,448 to about 8,600–8,800; including new files, the net increase is 900–1,600 lines**                                                                          |

**The early expectation of “8,448 → 5,000–6,000” was wrong**; the measured projection points in the
opposite direction. The reasons must be explained:

1. **The core benefit of this document is not fewer lines; it is eliminating an entire class of
   defects that “produce wrong values without reporting errors.”** The six manual save/restore sites
   (22 lines) become about 12 lines plus a guard type under SSA + RAII—**the line count is almost
   unchanged, but “forgot to restore” changes from a possibility into a compile error**.
2. **Pure-movement decomposition necessarily increases the line count.** Decomposing the 746-line
   `generate_call_expr_ir` into seven functions repeats the signature (the function already has
   `#[allow(clippy::too_many_arguments)]`, `7268`), the `&mut self` binding, and error propagation
   for each function. **“Splitting the file to reduce line count” is a misunderstanding—it reduces
   cognitive load, not physical lines.**
3. **The new verifier and allocator are net line increases.** These two items (roughly 900–1,600
   lines) are precisely **the carriers of the benefit**.

**An honest statement of the net benefit**:

> In terms of lines, this document will probably produce a **net increase**. The benefit lies in
> **verifiability**—turning defects that “produce wrong values without reporting errors” into
> invariants that “fail the check and report an error.” If line count is used as an acceptance
> criterion, this document will fail; the correct acceptance criteria are those in the “Batch
> Strategy” section.

**This stage intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see prohibition two in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is needed**—the legitimacy of the increase is established
by the separation-of-responsibilities argument: SSA-ification separates “register allocation +
definition discipline” from lowering into independent modules, and the increased code volume buys
the elimination of the two classes of manual discipline that “misalign without reporting errors and
merely produce wrong values”: six manual save/restore sites and the semantic reordering of
`arg_regs`.

## Key Decisions and Rationale

### Three Core Decisions

**Decision One: Temporary-Value Strategy—delete the three statement-level rollback sites so that
single definition becomes a mathematical consequence of construction.** The current rollback
(`1954-1959` / `3632-3638` / `4737-4742`) exists to reuse temporary slots. Deleting them makes
`next_temp` increase monotonically, so every temporary slot naturally has exactly one definition
site. **Differences in the guards**—for example, `3632` has an `result_reg.is_none()` guard while
the other two do not—disappear along with the hand-copied variations. The cost is increased slot
occupancy—`temp_high_water` already has a 255 upper-bound check (`1992-2000`) as a backstop.

**Decision Two: Do not perform mem2reg; perform explicit renaming only.** The reasons are given
under “Value Identification Method”: YaoXiang’s `&` / reference / ownership semantics make “which
slots are eligible for mem2reg” a type-system problem that requires the type representation unified
by [03](03-type-unification.md). **Doing mem2reg before 03 is guessing.** Explicit renaming only
requires changing the return-value semantics of one `next_temp_reg` site and deleting the three
rollback sites; it does not touch the control flow of any lowering algorithm.

**Decision Three: `Phi` uses方案 A (an IR-only pseudo-instruction expanded into a Move sequence).**
`executor/` and the `.42` format have **zero changes**, limiting the regression surface to L3. The
decisive reason is that changing the `.42` format triggers version-number issues and a full
compatibility discussion, while A’s size cost is irrelevant under interpretation (the executed
instructions are Moves, not Phis). The cost is that `Phi` is invisible in `dump_bytecode` (when
entering the C1/C2 stages, note that layer three of 07 must compare it).

### Rejected Alternatives

**A. Decompose everything at once (SSA + decomposition + `synth` boundary + allocator
simultaneously). Rejected.** This violates the core principle of 07: criteria must be tiered by
category. Mixing four batches into one PR mixes pure-movement changes with C4 changes, and snapshot
drift can no longer be attributed—when a snapshot changes, it is impossible to tell whether the
decomposition moved something incorrectly or SSA changed it incorrectly. **Rollback granularity
degrades from “change item” to “everything.”**

**B. Split the file first, then optimize ordering. Rejected.** Splitting does not eliminate any root
cause: the six manual save/restore sites remain scattered across 10 files, and the semantic
reordering of `arg_regs` still requires manual reasoning. Worse, **splitting first loses the
opportunity to “build criteria before changing anything”**—the split produces a large line-level
diff that gets mixed into the subsequent SSA diff, invalidating review. This has the same root cause
as the eight orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78 tests that
never ran): **if the order is wrong, every subsequent step accelerates on top of an incorrect
foundation.**

**C. Introduce an intermediate SSA layer without changing existing lowering. Rejected, but recorded
as “a third path once considered.”** The form keeps `ir_gen.rs` unchanged and adds a pass that
converts its non-SSA IR into SSA IR. Its **advantages** are that lowering remains untouched and
rollback is easy. **Reasons for rejection**: (1) It does not eliminate the root cause of defect
class 1—the three statement-level reclamation sites remain in `ir_gen.rs`, and the six save/restore
sites remain separated by 59–161 lines. A conversion pass can merge multiple definitions into `Phi`,
but **it cannot repair “the inner function’s names leak into the outer function”**—that is a
`cur_locals` save/restore error occurring before the IR form, and the conversion pass cannot see it.
(2) It turns SSA into a second representation—the repository already has the precedent of three
parallel type representations, and the project’s core lesson is that **“boundaries exist only in
human discipline.”** (3) `verify_loose` would become a permanent burden.

**D. Keep the current implementation and only add a verifier. Rejected as the sole solution, but it
is a component of this document.** RFC-039’s Alternative B reaches the same judgment: a gate can
prevent regression but cannot repair the current state. **However, what D can do must be stated
clearly**: D can **catch instances** of defect classes 1/2/3 (provided the verifier covers
dominance, type consistency, and inner isolation), but it cannot catch defect class 4
(`closure_captures` leakage)—that requires a cross-function liveness assertion beyond the boundary
of `verify(&ModuleIR)`. **Therefore, D is not an alternative to this document; it is a
prerequisite.**

## Known Limitations and Risks

### Risks

- **Net code increase of 900–1,600 lines** (new `verify.rs` / `regalloc.rs`). **This is not the risk
  point**—the 2026-10-03 decision canceled line-count / size gates, and the scale issue is resolved
  through separation of responsibilities (see prohibition two in [08](08-maintenance-mechanism.md)).
  The legitimacy of the increase lies in replacing the two classes of manual discipline that
  “misalign without reporting errors and merely produce wrong values”: six manual save/restore sites
  and the semantic reordering of `arg_regs`.
- **The “single definition” check in `verify.rs` is meaningless in non-SSA form** (`Operand::Local`
  permits multiple definitions)—07 records this limitation, and `verify_loose` is its degraded mode
  before this batch.
- **Deleting statement-level reclamation changes the temporary-slot allocation pattern**
  (implemented in 7b.4, together with 7a.1): after reclamation is deleted, slots are reused by the
  linear-scan allocator according to live intervals, and **the allocation result changes**—this is
  precisely why C4 must run against the full corpus; the measured 403/403 differential was empty.
- **`u8` / 255 slot upper bound**: the two corpus cases that exceeded the limit after reclamation
  was deleted (`string_ops.yx` with 354 monotonic slots, `list_comp.yx` with 323 monotonic slots)
  are compressed by the allocator to **15 / 24 frame slots**; the budget gate now reports E3014 only
  when the post-allocation frame truly does not fit (with the function-body declaration span),
  rather than incorrectly rejecting based on “cumulative temporary count.”
- **Advantages must also be recorded**: turning “errors that cannot be tested” into “invariants that
  can be tested”; no backend changes (`executor/` and `.42` remain unchanged); no changes to
  `Instruction` semantics (all 76 → 77 variants are retained, and all 50 `translate_*` functions are
  retained); incremental implementation (each item can be reverted independently).

> **All open questions originally listed in this section have been adjudicated.** The item-by-item
> decisions are recorded in
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50). **This
> document leaves no pending items.**

## See Also

### Documents

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) — the
  overarching framework; four-layer model, criterion tiers, and P1-P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard prerequisite**; definitions for
  criterion category C4, `verify_loose` / `verify_ssa`, the three criterion layers, and the snapshot
  immunity limitation for `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard prerequisite**; convergence of three
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — the `Obligations` ledger; ownership of the
  `ReleasePlan` `PlanId` refactoring
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — eight orphan test trees; a cautionary example
  of “creating the directory first and then failing to wire it up”

### Code Locations

**IR Definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` (scope of [03](03-type-unification.md))
- `src/middle/core/ir.rs:12-20` — `Operand`, 7 variants
- `src/middle/core/ir.rs:47-533` — `Instruction`, 76 variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (the feasibility basis for the
  `PlanId` approach)
- `src/middle/core/ir.rs:689-719` — accessors such as `all_instructions`

**Defect Class 1 (Multiple Definitions and Save/Restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for the seven nested-function-body
  entry points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — the sole slot-table extraction + E3014
  budget point (`MAX_REGISTERS = 255`), combining block splitting / slot allocation / table
  extraction
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only inside `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (the sole producer of `value_slots` and
  `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level reclamation
  deleted (7b.4); slots are now reused by the allocator
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — the “jump target exists” invariant from 07

**Defect Class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  a clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill with 0” fallback

**Defect Class 3 (Span Keying)** — the following are **audit-time** evidence pointers (after the 4.5
key migration, the `release_plan` / `overload_resolutions` keys have been converted to `PlanId`; see
[02](02-stage-contract.md) §2, “Landing Form of Cross-Layer Contract Keys,” for current pointers;
`method_def_ordinals` was eliminated by 7c.3 through mechanism three):

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of the three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write site of
  `method_def_ordinals` (key is the unqualified `"Type.method"`; **the field was deleted in 7c.3**,
  and this is audit-time evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — the two fields in the transmission structures
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — definition and
  production of `ReleasePlan`
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer transmission
- `src/frontend/core/typecheck/inference/expressions.rs:4366` / `statements.rs:2758` / `2857` —
  production of `overload_resolutions`

**Defect Class 4 (Implicit Ordering Dependency)**

- `src/middle/core/ir_gen.rs:4143` / `4245-4256` — AST synthesis and callback in
  `generate_spawn_for_ir`
- `src/middle/core/ir_gen.rs:6641` / `6698-6714` — the equivalent handshake in
  `generate_spawn_expr_ir`
- `src/middle/core/ir_gen.rs:6543` / `6571-6572` / `6589-6593` / `6600` — `pending_env_*` and
  `closure_captures`
- `src/middle/core/ir_gen.rs:6284` / **`458`** — the two read sites of `closure_captures`
- `src/middle/core/ir_gen.rs:510` / `1266` / `1399` — three other `ast::Type` construction sites

**Downstream**

- `src/middle/core/bytecode.rs:127-554` — `BytecodeInstr`, 66 variants
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule` (1,408
  lines)
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hardcoded discards (compare `2344` /
  `2347`); old audit records, with review conclusions in this document’s section “Tracking Hardcoded
  Discards” (two real losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (bridge awaiting removal in
  [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — nine NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` upper
  bound of 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; the file contains 83 constants
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current Test State**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]`, 0 `mod tests`
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, 29 tests in
  total; `def_assign` / `local_slots` positively pin DefId and slot naming, with no IR
  structural-invariant validation
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — four references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the final test in the file; 1,209 lines / 23 `#[test]`
  functions in total)

**Engineering Configuration**

- `Cargo.toml:37-39` — dev-dependencies include only `criterion` / `proptest`; `[dependencies]`
  contains no regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans the `/rfc/draft`
  directory; this document is not in that directory and is referenced by RFC-039 and this
  directory’s index

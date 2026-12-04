# SSA Transformation of the Intermediate Representation

> **Companion design document.** This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). See the main
> body of RFC-039 for the four-layer model, acceptance-criteria classification, and execution-stage
> ordering; see the [index of this directory](index.md) for the positioning of each companion
> document.

## Positioning and Scope

This document addresses the IR construction discipline of layer L3 and proposes a construction
method enforcing “one definition per value” for `src/middle/core/ir_gen.rs` (8,448 lines). **The
goal is not to introduce a new instruction set, but to eliminate three classes of discipline defects
that fail without producing any errors**:

1. Six manually separated register save/restore sequences located dozens of lines apart;
2. Semantic reordering of `arg_regs` shared by six branches within `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This document is responsible for: changes to the IR shape (`Operand` / `Instruction`),
temporary-value allocation discipline, explicit cross-layer contracts, decomposition of
call-expression dispatch, and integration of the IR static verifier.

This document is not responsible for: convergence of type representations
([03](03-type-unification.md)), stage contracts and the obligation ledger
([02](02-stage-contract.md)), definition and gating of equivalence criteria
([07](07-equivalence-oracle.md)), frontend paradigms ([05](05-frontend-paradigm.md)), or cleanup of
dead code and empty-headed designs ([06](06-cleanup-inventory.md)). This document repeatedly cites
the conclusions of those documents without repeating their arguments.

**The criterion category** follows **C4 (IR shape changes)** from
[07 Equivalence Criteria](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, without requiring exact equality of IR snapshots. SSA transformation necessarily
changes the IR shape; insisting on snapshot equality would encourage the team to weaken the
criterion (the trap recorded in 07).

**Its position in the RFC-039 stage sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, with acceptance requiring behavioral equivalence and a green `verify_ssa`). The
implementation batch numbers within this document (Batches a–d) are distinct from the ordering
within P7: the former are this document’s incremental strategy, while the latter are RFC-039’s
global stages.

## Feasibility Premises

**Verified facts.** The IR already possesses **all structural prerequisites** required for SSA
construction:

| SSA prerequisite             | Current repository state                                                                                         | Location                                                               |
| ---------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Explicit CFG                 | `BasicBlock { label, instructions, successors }`                                                                 | `BasicBlock` in `src/middle/ir/ir.rs`                                  |
| Explicit entry block         | `FunctionBody::Code { blocks, entry, locals }`                                                                   | `FunctionBody` in `src/middle/ir/ir.rs`                                |
| Nested scope information     | `LocalSlot::scope_depth` (“0 = function-parameter level, used to disambiguate duplicate names in nested scopes”) | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Three-address form           | 76 variants, 54 with `dst: Operand`, and 3 with `dst: Option<Operand>`                                           | `Instruction` in `src/middle/ir/ir.rs`                                 |
| Per-instruction span         | Every variant has a `span: Span` field                                                                           | Same as above                                                          |
| Value types can be annotated | `LocalSlot::ty: MonoType`                                                                                        | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Slot-count upper-bound check | Single extraction and E3014 budget gate (`MAX_REGISTERS = 255`)                                                  | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4 onward) |

**If these prerequisites were absent, this document’s cost estimate would be completely different.**

**The two decisive points are:**

**First, SSA transformation is not a new capability; it removes a capability dependency.** In the
current implementation, temporary slots are **deliberately designed to be defined multiple
times**—`generate_function_ir` and `generate_block_ir` in `src/middle/lower/stmt.rs`, and
`generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs`, explicitly roll `next_temp` back in
three places. The first step of SSA transformation is to **delete these three rollbacks** and make
`next_temp` increase monotonically. Once they are deleted, **each temporary slot naturally has
exactly one definition point**—unique definition changes from “a rule requiring verification” to “a
mathematical consequence of the construction method.” Batch a only converged the save/restore
surface (see “Defect Class 1”); the three rollbacks were deleted together with 7b.4 in Batch b (the
allocator took over slot reuse) on 2026-11-22.

**Second, the slot-count upper bound is a hard check, and deleting the rollbacks briefly caused the
slot count to become unbounded (resolved in 7b.4).** The budget gate in `src/middle/lower/scope.rs`
reports E3014 when the count exceeds 255. After experimentally deleting the three reclamation sites
and running the full corpus, two corpus cases crossed the limit and triggered E3014:
`src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; the peak slot count for the
remaining corpus rose from 51 to 211. **After 7b.4 landed:** the linear-scan allocator reuses slots
according to live intervals, and the two corpus cases were measured at **15 / 24 frame slots** (344
/ 304 values); the remaining 403/403 corpus cases are behaviorally equivalent. E3014 henceforth
means only “post-allocation frame slots >255.”

**The combined meaning of these two points is:** lowering already maintains all the bookkeeping
information required for SSA, but **reclaims and discards it**; 7b.4 makes the allocator responsible
for slot reuse and removes reclamation. The main SSA workload lies in decomposing
`generate_call_expr_ir` and making cross-layer contracts explicit, not in building new IR expressive
power.

### Prerequisite Dependency: Unification of Type Representations

**Verified facts.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`, and `LocalSlot::ty`
(`ir.rs:656`) uses `MonoType`. The third representation on the serialization side is `ir::Type`,
bridged by `impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **the IR contains two type representations simultaneously, and one of them directly
`pub use`s the AST type.**

SSA transformation must add a `Phi` variant, record a type for every SSA value (for the “type
consistency” invariant in verifier 07), and determine whether the types of two predecessors at a CFG
merge point are compatible. **If type representations have not yet converged, SSA will require a
separate type-compatibility check for every representation**—and the third representation will grow
accordingly.

This is not a question of “which should be done first”; it is a question of **how to avoid producing
three sets of type-compatibility logic**.
[03 Type Representation Unification](03-type-unification.md) must first converge `pub use ast::Type`
at `ir.rs:3` and remove the bridge at `bytecode.rs:2353`. Item 6 of the change list explicitly
records that `ir.rs:3` **is not modified by this document**.

## Current State: Four Classes of Defects

`ir_gen.rs` is not “an ugly file that nevertheless works.” It is a file that **places correctness on
the burden of human line-by-line review**:

- The file contains **0 `#[cfg(test)]` blocks and 0 `mod tests` modules** (measured).
- `src/middle/core/tests/mod.rs` declares three modules—`bytecode` / `def_assign` /
  `local_slots`—with 29 tests in total. `def_assign.rs` and `local_slots.rs` **positively** cover
  ir_gen’s DefId allocation and local-slot naming (sentinel-level), while the four references to
  ir_gen in `bytecode.rs` (`421` / `423` / `1028` / `1173`) are **all negative assertions**—“ir_gen
  does not emit,” “ir_gen also does not construct,” and “the ir_gen frontend does not construct the
  corresponding IR.”

In other words: ir_gen has 29 sentinel-level tests pinning local behavior, but **no verification of
IR structural invariants** (dominance, unique definition, jump targets, type consistency)—none of
the three modules declared by `middle/core/tests/mod.rs` makes positive assertions about the overall
IR shape.

This file also happens to contain several classes of defects that **compile successfully, pass all
checks, and continue running correctly while producing incorrect values**. Their common property is:
**failure produces no error**.

This is where the highest risk lies. The problem is not “the function is too long” or “the naming is
confusing,” but **there is no machine-executable enforcement mechanism for this file’s core
invariants**.

The contract “save before generating a nested function body and restore afterward; otherwise inner
function names will leak into the outer scope” is enforced by the type system: `NestedBodyGuard` in
`src/middle/lower/scope.rs` exclusively holds `&mut` access to the generator, with exactly one
implementation each for frame removal and restoration (see “Defect Class 1”).

**Why simply “adding a verifier is enough” does not hold**: a verifier can **catch** these defects,
but it cannot catch the **causes** of those defects. The cause was not “a reviewer missed it during
inspection,” but:

> **The current IR shape itself permits a slot to be defined multiple times, and ir_gen’s
> temporary-register allocator deliberately depends on that fact.**

Concrete evidence is the three statement-level register reclamations (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`). At the end of every statement, they **roll `next_temp` back**
to the greater of “the last named slot ⋈ `temp_floor`”
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot is **written repeatedly within the same function body**, and its number of
writes, write order, and live intervals are completely determined by a single manual decision:
**when to roll back**.

Under this shape, “unique definition” is not a rule that can be introduced incrementally; it
**directly conflicts with the register-allocation strategy**. SSA transformation is therefore not a
matter of adding a check to existing code; it is a matter of **replacing the allocation strategy
that depends on multiple definitions**. The good news is that replacing this strategy is
inexpensive—see “Feasibility Premises” above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (the Three Reclamation Sites Were Deleted in 7b.4)

**Verified facts.** There are seven entry points that require save/restore before entering a nested
function body. Batch a (7a.2) converged them into one RAII guard: `NestedBodyGuard<'a>` in
`src/middle/lower/scope.rs` (`Deref`/`DerefMut` to the generator, unconditional restoration in
`Drop`, and `#[must_use]`).

| Entry function                       | File                               | Guard form                    | Restoration scope                                       |
| ------------------------------------ | ---------------------------------- | ----------------------------- | ------------------------------------------------------- |
| `generate_method_ir`                 | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Slot table + span (the three counters are not restored) |
| `generate_function_ir`               | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Same as above                                           |
| Nested-function definition call site | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter`      | Slot table + span + three counters                      |
| `generate_lambda_body_ir`            | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_anon_binding_ir`           | `src/middle/lower/globals.rs`      | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_curry_innermost_func`      | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                           |
| `generate_curry_function_ir`         | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                           |

- Frame removal occurs only in the two constructors (`enter` / `enter_decl`), and restoration occurs
  only in `Drop`; the guard exclusively holds `&mut` access to the generator for its lifetime, so no
  second `&mut` is available in scope, and `?`/early returns all restore through `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`; from 7b.4 onward,
  `next_temp_reg` maintains only the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was deleted together with the three reclamations).
- `enter_decl` does not restore the three counters: after a function body or method body returns to
  the module-initialization flow, subsequent definitions continue from the child body’s terminal
  value number. This is the constraint behind zero C1 snapshot drift and the meaning of “the
  declaration surface restores only the table.”

**Unified accounting and a single budget point (from 7b.4 onward):** `finalize_code_body` in
`src/middle/lower/scope.rs` is the sole table-extraction and budget point—it extracts the table
using `frame_slots = named_base + max_live`, reports E3014 with the function-body span when the
limit is exceeded, and defines `MAX_REGISTERS = 255` in exactly one place in the repository. All six
function-body forms (function / method / lambda / anonymous binding / intermediate curry layer /
innermost curry layer) are finalized through it, so there is no second definition of “how many slots
a function body should have.”

**The three statement-level reclamations were deleted (landed with 7a.1 in 7b.4, 2026-11-22):** the
reclamations had been copied manually into `generate_function_ir` / `generate_block_ir` (with a
`result_reg.is_none()` guard) / `generate_lambda_body_ir`; after the allocator took over slot reuse,
they degenerated into identity operations, so even the guards, the `temp_floor` / `saved_temp_floor`
bookkeeping, and the loop-entry/exit bookkeeping in `loops.rs` were deleted. Module initialization
and top-level statements still use the old monotonic-slot path with `value_mode=false` (without
running the allocator); their slot numbers and table lengths shift with the number of named slots in
function bodies (three snapshots measured; behavioral equivalence is covered by 403/403).

**Consequences (current shape):** the guard exclusively holds `&mut`, restoration has only one
implementation in `Drop`, and there is no writable location where a restore could be omitted; the
temporary-slot dependency on “one slot defined multiple times” has disappeared with the reclamation
deletions—value slots are reused by the linear-scan allocator according to live intervals, giving
the value-unique-definition criterion of `verify_ssa` a construction-side basis.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified facts (as of the audit; current locations have been updated in accordance with the 7c
Batch c decomposition).** `generate_call_expr_ir` is now located in `src/middle/lower/expr/call.rs`
(split out of `src/middle/core/ir_gen.rs`, which no longer exists), as a single function. Its
signature accepts `func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span`
/ `call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is
the decision-consumption key from RFC-039 D20). Internally, multiple branches share the same
`Vec<Operand>` and perform **semantic rewriting** (the line numbers below are from the audited
version; after the split, locate by symbol):

| Line        | Semantics                                                                                                                                                 |
| ----------- | --------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `7395`      | Namespace call: flattens according to `slots` and then recollects—named-argument reordering                                                               |
| `7724`      | Struct construction: unwraps `final_args` slot by slot and recollects—field reordering                                                                    |
| `7835-7848` | Function call: named-argument reordering; `7838-7846` **adds a new register whose value is 0** for a missing slot (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—clones before emitting instructions                                                                    |

The original form of the four reorderings is:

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
reports E1010. As a runtime safety measure, fill with 0 (the normal path never reaches this point).”

**Current state of named arguments (after narrowing in 4.9.9):** before reordering, named arguments
are bound according to the **declaration-time formal-parameter name table**—the shared criterion
`arg_binding::bind_args_to_params`. On the IR side, the name table is obtained through
`lookup_param_info`; its sources are this unit’s `fn_param_names`, cross-unit method candidate
groups (`method_param_info`, queried using the qualified name from `method_dispatch_name`), and the
module export surface. Cross-unit method arms without overload resolution do not carry named
arguments (the old behavior silently discarded them; the known gap is recorded in 09 under 4.9.9 →
4.9.10). The “fill with 0” behavior in the table above remains a runtime safety net for positional
arguments and fallback arms and is unreachable on the normal path.

**This design has two risks**:

1. **Misalignment produces incorrect values rather than errors.** The six branches independently
   determine the final order of `arg_regs`, and no ordering assumption causes a panic.
2. **Normalized snapshots are immune to it.** 07 records this limitation: after the snapshot tool
   renames temporary values by “first-occurrence order,” “the third argument should have used the
   fifth register” is identical in the snapshot. **This class of defect has no snapshot-level
   criterion at all during stage C4.**

**Additional verification: the struct-construction path has no duplicate-slot guard for
reordering.** `final_args` at `7724` is populated according to “positional arguments occupy their
slots first, and named arguments overwrite by field name.” **Before overwriting, there is no
duplicate-slot check such as `slots[idx].is_some()`** (compare the namespace path at `7381`, which
has one)—when a named argument silently replaces a positional argument, there is neither a panic nor
a diagnostic. Furthermore, the **argument evaluation order** (source order) diverges from the final
`arg_regs` order (field-declaration order) here. **The assertions in 7d.2 cover only the three
“missing-slot” cases and do not cover “duplicate slots”**—a named argument in struct construction
can still silently replace a positional argument (this branch is reachable only when “type checking
has already reported an error, but IR generation still proceeds”; the shared criterion rule ③ on the
type-checking side, `bind_record_ctor_args`, already rejects it with E1111). This gap requires a
separate fix and will not be closed with 7d.

### Defect Class 3: Silent Failure of Span-Keyed Cross-Layer Contracts (**Eliminated**, 2026-10-13 / RFC-039 D20, WBS 4.5)

**Verified facts (at the time of the audit).** The repository has **two** Span-keyed cross-layer
contracts:

| Contract               | Declaration                                                                                                                            | Production                                                                                                             | Propagation                                                                           | Consumption                                                                                                                   |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                              | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (statement identity from dispatching `walk_stmt`) | `typecheck/types.rs:38` ← passed by `checker.rs` ← `ir_gen.rs:360` (clone read point) | `ir_gen.rs:3103` (`ReleasePlan::consume`, sole entry point; settlement-complete marker at `:1095`)                            |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger in one structure, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only forwards and merges)    | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held as an ir_gen field         | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement-complete marker at `:1097`) |

The shape at the time of the audit (`ir_gen.rs:1942`, **now nonexistent**) was:

```rust
// NLL Release: insert Drop instructions at statement boundaries
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

With `if let Some`—**if the lookup fails, it simply fails: there is no else branch, no assertion,
and no counter**. If the two sides compute spans differently in any respect, the **Drop instruction
silently disappears with zero errors**. The Drop sequence for refinement types is a central carrier
of the project’s ownership semantics (`ReleasePlan` is its concrete embodiment), and yet its
concrete application was once silent.

The same pattern at `7420` / `7493` (`if let Some(mangled) = self.overload_resolutions.get(span)`)
causes overload resolution to fall back to the default binding.

**Disposition (landed in 4.5):** both keys were changed to the structural identity `PlanId`, and
consumption is **accounted for on a hit** (the read and the accounting occur in the same call). A
non-empty difference is reported as an **E-level `W1090`** at the sole settlement point—“not found”
is no longer silent. See [02](02-stage-contract.md) §2 “Implemented Form of Cross-Layer Contract
Keys” for the implemented shape and criteria; the line numbers here (`1942` / `7420` / `7493`) are
retained as audit-time evidence and are not current pointers.

> **`method_def_ordinals` is not Span-keyed (eliminated in 7c.3).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the traversal order of
> definitions with the same `base_name`. Its risk was **different**: definition-order dependence—if
> generation order differs from type-checking registration order, the same function name can resolve
> to a different target. See mechanism three in “Additional Mechanisms for Span-Keyed Problems” for
> the implemented shape: the definition name is produced once by type checking based on declaration
> identity, and lowering only reads and consumes it.

### Defect Class 4: Implicit spawn/lambda Handshake (Eliminated in 7c.1)

**Eliminated.** spawn and spawn-for previously required the caller to write `pending_env_vars` /
`pending_env_names` first, after which the synthesized Lambda consumed them; closure bodies
separately used `closure_captures` to determine whether a variable was read as an upvalue. Three
fields placed correctness on the burden of call order and manual cleanup: a nested synthesized
closure could mistake an outer local slot with the same name for a captured value, and early return
from closure-body generation could leak capture state into later unrelated lowering.

7c.1 converged synthesized AST into `middle/lower/synth.rs`, replaced the three shared fields with
an explicit `SynthEnv`, and registered named captures as lexical upvalues. The nested frame is
restored according to symbol-table depth on exit, so error paths no longer leave capture state
behind. See “`synth.rs` Boundary” for the implemented structure.

### What SSA Will Not Solve (an Honest List)

| Problem                                                               | Location                                                                                                                                                 | Why SSA does not solve it                                                                                                                                                                                                             |
| --------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `compile_pattern` complexity                                          | `ir_gen.rs:5390-5687`, **298 lines**, recursively calls itself 4 times (`5473` / `5504` / `5619` / `5640`), with external call site `5270`               | Dispatch complexity for pattern matching (union payload / tuple / struct / literal / nested) is **intrinsic to the algorithm**. SSA only turns the `JmpIfNot` produced by a guard into `Phi`; it does not reduce the number of guards |
| `eval_const_expr` complexity                                          | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                                  | Constant-folding expression coverage is unrelated to SSA                                                                                                                                                                              |
| Span-keyed failure (**eliminated**)                                   | Audit-time locations: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`)—`PlanId` keys + mandatory settlement after 4.5                   | **SSA does not touch this layer at all** (the conclusion is unchanged). It was resolved independently by the obligation-ledger mechanism in [02](02-stage-contract.md); see mechanism two in “Handling Span-Keyed Problems”           |
| Number of `Instruction` variants                                      | 75 (`Instruction` enum in `ir.rs`; includes `Phi` introduced by 7b.1a)                                                                                   | SSA adds `Phi`, a **net change of +1** (already landed). Variants correspond to bytecode opcodes or degrade to NOPs and will not decrease because of SSA; under Option A, `Phi` is an IR-only pseudo-instruction and adds no opcode   |
| Definition-order dependence in `method_def_ordinals` (**eliminated**) | Audit-time locations: `ir_gen.rs:224` / `369` / `1692-1702`; implemented in 7c.3; see mechanism three in “Additional Mechanisms for Span-Keyed Problems” | Similar to Span keying but with a different cause; definition names are now produced by type checking based on declaration identity, and lowering only reads them                                                                     |

## Target Design

### Definition of the SSA Shape

**Design judgment.** The target shape is as follows.

#### How the `Operand` Variants Change

The `Operand` enum in `ir.rs` has five variants. **Repository-wide measurements** (hit counts
obtained by summing `git grep -c` by file over all of `src/`, including tests; construction-point
counts refer to value-position constructions):

| Variant             | Repository-wide measurement                                                                                                                                                                        | Disposition                                                                                         |
| ------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| `Const(ConstValue)` | 35 files / 148 hits                                                                                                                                                                                | **Retained**, unchanged                                                                             |
| `Value(ValueId)`    | 7 files / 26 hits; **0 production construction points** when introduced in 7b.1a; from 7b.2 onward, `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)               | **Retained** (introduced in 7b.1a)                                                                  |
| `Local(usize)`      | 29 files / 417 hits                                                                                                                                                                                | **Retained, but semantics split** (below)                                                           |
| `Arg(usize)`        | 8 files / 11 hits                                                                                                                                                                                  | **Retained**, as the implicit definition at function entry (a parameter is a definition in block 0) |
| `Global(usize)`     | 16 files / 26 hits                                                                                                                                                                                 | **Retained**, unchanged                                                                             |
| `Temp(usize)`       | **0 construction points** (the handling arm exists only in `OperandResolver::to_reg` and `is_register` in `codegen/operand.rs`, and is deleted along with the variant)                             | **Deleted** (dead variant, 7b.1a)                                                                   |
| `Label(usize)`      | **0 construction points**                                                                                                                                                                          | **Deleted** (dead variant, 7b.1a)                                                                   |
| `Register(u8)`      | **0 construction points** (the comment at the original variant declaration said “Added for codegen,” but codegen uses `OperandResolver` in `codegen/operand.rs` and never constructs this variant) | **Deleted** (dead variant, 7b.1a)                                                                   |

`Local(usize)` is split into two variants because it currently **simultaneously serves two mutually
exclusive semantics**—“the storage location of a named variable” (which may be written multiple
times) and “a compiler temporary register” (which should be written only once):

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA value: densely numbered within a function, uniquely defined
    Value(ValueId),
    /// Storage slot for a named local variable: addressable, multiple definitions allowed (non-SSA portion)
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` is a new `u32` type (`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`),
densely numbered within a function, **monotonically increasing and never rolled back**. The split
and `ValueId` were landed in 7b.1a (`Operand` enum in `src/middle/ir/ir.rs`); the production side
(`next_temp_reg` changed to produce `Operand::Value`) was landed in 7b.2 (see “Production Form of
Value Identification” below).

#### `Phi` as a New `Instruction` Variant

```rust
/// Merge point: each predecessor basic block supplies one definition of this value
/// incoming is sorted by predecessor block label in ascending order (guaranteed at construction for easy normalization)
Phi {
    dst: Operand,                                  // Must be Operand::Value
    incoming: Vec<(usize, Operand)>,               // (predecessor label, value from that predecessor)
    span: Span,
},
```

There are three construction constraints (see the first layer of [07](07-equivalence-oracle.md)):

1. `incoming.len() == the number of predecessors of this block`.
2. The label set of `incoming` == the label set of all blocks in `blocks` whose `successors` contain
   this block’s label.
3. All `incoming` values have the same `MonoType` (**dependent on the type representations having
   converged in 03**).

**Implemented status of `verify_ssa` (the first three constraints were completed in 7b.1b):**
constraints 1 and 2 require the value table and block-level CFG. They were landed in **7b.1b** as
two criteria: “block-level predecessor count” and “predecessor label set.” The predecessor set is
inferred from `BasicBlock.successors` (`block_predecessors` in `src/middle/ir/verify.rs`); a count
mismatch reports only the count, while a set mismatch reports the set, so the same defect is not
reported twice. Constraint 3, per-input type consistency, landed at the same time and obtains values
from the value table at `values[v].ty`, **reusing the existing `types_compatible`** (no third
type-compatibility check was introduced; convergence of the type representations in 03 remains
“Prerequisite Two (hard)”; even then, `ValueInfo::ty` remains `MonoType`). The violation category
for all three criteria is `InvariantKind::PhiConsistency`.

**Three forms where the type is unavailable (explicitly registered, never silently permitted):** an
empty value table means the basis for judgment does not exist (the invariant shape of module
initialization / top-level statements, the `value_mode=false` path); a non-empty value table with an
out-of-range `ValueId` is a violation; and a non-`Value` operand (`Const` / `Local` / `Arg` /
`Global`) has no value-table type source and is therefore not judged.

**Measured prerequisite (fulfilled in 7b.3):** before 7b.3, every production construction of
`BasicBlock.successors` in the repository used `Vec::new()` (block-level predecessors were always
empty, and the predecessor-count and predecessor-set criteria were then exercised only by synthetic
fixtures). **From 7b.3 onward, block-level `successors` are populated for real by `partition_blocks`
in `src/middle/ir/ir.rs` at every production construction point** (all six in `lower` plus the
synthesized function body in codegen use this sole entry point; loop / branch blocks produced by
`lower` have multiple blocks, multiple outgoing edges, and back edges), so the predecessor-count and
predecessor-set criteria have data from real IR—the registration-consumption loop is pinned by
direct-drive tests on actual lowering output. The production construction points of `Phi` remain at
0 (production belongs to a later batch); when they are introduced, they will be directly subject to
these criteria.

7b.1a only introduced the variant: lowering has 0 production construction points (and still has 0;
production belongs to a later batch). The consumption side in `translator.rs` was **landed in
7b.3**: under Option A, `Phi` is expanded at block entry into a sequence of `Move` instructions (a
group is placed at the merge block’s entry, existing `JMP` instructions skip between groups, and
incoming-edge jumps are redirected to the group’s start according to the predecessor). The `Phi` arm
of `translate_instruction` is an unreachable E8001 defensive arm (`executor` never sees a `Phi`).

**Handling of the `3632-3638` guard issue:** the reclamation in the current `generate_block_ir` has
an `if result_reg.is_none()` guard (the comment at `3626-3631` states that in an expression-operand
block, the outer scope may hold sibling argument temporaries that live across blocks). After SSA
transformation, this guard is **no longer needed**—because temporary values are no longer rolled
back, a sibling argument that lives across blocks holds its own `ValueId` and is unaffected by
rollback. **This is one place where SSA transformation can genuinely simplify the code rather than
merely rename things.**

#### Value Identification

**Design judgment:** do not perform memory promotion (mem2reg), do not use virtual-register
numbering, and **perform explicit renaming only**. The reasons are:

- YaoXiang’s `&` / reference / ownership semantics make “which slots may be promoted to memory” a
  **type-system problem**, not a CFG problem. It has been verified that `LocalSlot::ty: MonoType` in
  `ir.rs` carries complete type information, but determining “whether this `MonoType` may be
  promoted to memory” requires the converged type representation and coordination with
  refinement-type rules. **Performing mem2reg before 03 would be guessing.**
- Explicit renaming only requires changing the return-value semantics of `next_temp_reg()` (in
  `src/middle/lower/scope.rs`) and deleting the three rollbacks; **it does not touch the control
  flow of any lowering algorithm**.

**Value-table shape (landed in 7b.1b):** `FunctionBody::Code` gained `values: Vec<ValueInfo>`, where

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (from the eliminated named slot); None means a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // Label of the defining basic block
}
```

The accessors have the same shape as the existing accessors (`impl FunctionIR` in
`src/middle/ir/ir.rs`): `values()` is read-only and returns an empty table for TypeDecl (mirroring
`locals()`); `values_mut()` is mutable and panics for TypeDecl (mirroring `blocks_mut()`).

**Production form (landed in 7b.2):** `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` in the current function body’s value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The implemented form is as follows:

- **Counter isolation:** `ValueId` is issued by an independent counter, `next_value: u32`; it starts
  at 0 for each function body, increases monotonically, and is never rolled back. `NestedBodyGuard`
  saves and restores it together with the value table (one set per function body); the three
  statement-level reclamations only roll back `next_temp` (slots) and do not touch `next_value`;
  each curry layer resets it (one `FunctionIR` per layer). Module initialization and top-level
  statements have no value table—when `value_mode=false`, `next_temp_reg` degrades to the old
  `Local` slot allocation, leaving the initialization sequence unchanged.
- **Source of `ty`** (uses only information already available in lowering and does not introduce a
  new type inferencer): literals use `ConstValue::mono_type()` (the constant-type mapping in verify
  is converged to a single source); variables / calls consult the type-checking result and
  bound-function return type at the `generate_expr_ir` entry point; comparison / logical /
  string-family / forward-propagation forms are filled in at function-body finalization according to
  instruction semantics. Where unavailable, the result is an **explicit unknown
  `MonoType::TypeRef("?")`** (not a silent `Int(64)` placeholder; `LocalSlot.ty` is never read).
  Across 232 snapshots, 9,425 values contain 7,080 real types and 2,345 explicit unknowns (24.9%);
  unknowns are concentrated in call / field / index / container-construction forms.
- **`defining_block`:** takes the current block label during generation; **block splitting was
  landed in 7b.3** (a real lowering `while` body has multiple blocks), but the field still takes the
  generation-time `cur_block_label` (currently always 0), so it does not yet agree with the real
  defining block. When the 232 snapshots were regenerated in 7b.4, this field was not changed (the
  `@block` in the `values` section did not drift); correction must occur in the same batch as
  regeneration of the `values` section and is **explicitly handed over to the `Phi` production
  batch**.
- **`debug_name`:** always `None` (named variables remain `Local` and are not migrated to the value
  table).
- **Indexing:** `value_slots: Vec<usize>` has the same indexing as `values` (index = ValueId) and
  records the value-to-frame-slot mapping; from 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`), and codegen’s `OperandResolver` only consumes it rather
  than allocating.

`values` and `locals` coexist: `locals` holds addressable named variables (which may have multiple
definitions), while `values` holds single-definition SSA values. **The existence of `locals` does
not violate SSA**—it is precisely the “storage” portion outside SSA (LLVM’s alloca model).

**Division of responsibility with `LocalSlot::origin`:** these are **two dimensions** and must not
be conflated. `LocalSlot::origin` (the **slot-identity** field landed for origin side 2.1.4,
recording the generating `FrameId` of the slot) answers “which frame does this slot belong to,”
whereas `ValueInfo.defining_block` answers “in which basic block is this SSA value defined?” Value
identity belongs to `ValueInfo`, and slot identity belongs to `LocalSlot::origin`; 7b.1b only added
the value table and **does not change `LocalSlot::origin`** (measured as zero changes).

#### Change-Volume Estimate

| Item                                                                | Estimate                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `next_temp_reg` modification                                        | ~15 lines                             | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Deletion of three statement-level reclamations                      | −15 lines                             | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Converging six save/restore sites into RAII                         | Net ±0 lines                          | See “Itemized Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `ir.rs` structural changes                                          | +120–180 lines                        | `ValueId` / `Phi` / `ValueInfo` / value table; **the first two landed in 7b.1a and the latter two in 7b.1b** (measured: `src/middle/ir/ir.rs` 7b.1a +37/−3 and 7b.1b +36/−0 ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` 7b.1a +63/−14 and 7b.1b +162/−13 ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Add `Phi` arm to `translator.rs`                                    | +25–40 lines (pending 7b.3)           | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `executor/`                                                         | **Zero changes**                      | Option A: `Phi` is an IR-only pseudo-instruction expanded into a sequence of Moves in `translator.rs`; it does not enter the bytecode (Decision Three)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| Call sites changed to produce `Operand::Value` for temporary values | Mechanical replacement (pending 7b.2) | **Measured** (`git grep -c` summed by file over all of `src/`, including tests): `Operand::Local(` occurs 415 times in 28 files, of which `src/middle/lower/` contains 332 occurrences in 14 files; the single production point for temporary values is `next_temp_reg`. **Measured in 7b.2 (re-measured against the baseline revision and net landed change):** `next_temp_reg()` has 140 call sites in 14 files, the `result_reg: usize` parameter chain spans 35 functions plus 3 `Option<usize>` result positions, and `src/middle/lower/` contains 342 occurrences of `Operand::Local(`; the code pen recorded +23319/−12495 across `src/`, of which regeneration of 232 IR snapshots accounts for +21866/−11950, leaving +1453/−545 in source and tests (mechanical replacement and normalization rendering, mono projection, and six direct-drive tests; also includes five error-code artifacts committed with the change) |

### Itemized Disposition Table

| Defect class                                                 | Eliminated by SSA?         | Disposition                                                                                                                                                                                                                                                                                                                                                                                               | Criterion                                                                                                             |
| ------------------------------------------------------------ | -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- |
| **1. Multiple definitions and manual save/restore**          | **Yes (resolved in 7b.4)** | Seven nested-function-body entry points converged into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and the counters), turning “forgot to restore” into a compile error; the three statement-level reclamations were deleted with 7b.4 (the allocator reuses slots by live interval), and temporary values no longer occupy `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose`/`verify_ssa`                                           |
| **1b. Inconsistent accounting**                              | **Yes (already landed)**   | Unified in `finalize_code_body` in `src/middle/lower/scope.rs`: table extraction is based on `frame_slots`, and the E3014 budget check occurs at the same point with the function-body span; all six function-body forms are covered; `MAX_REGISTERS` is defined in exactly one place in the repository                                                                                                   | Corpus differential + zero snapshot drift                                                                             |
| **1c. Criterion for the three statement-level reclamations** | **Yes (landed in 7b.4)**   | The three reclamations, the `result_reg.is_none()` guard in `generate_block_ir`, and the `temp_floor` bookkeeping were deleted; slot reuse is now owned by the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                            | C4: behavioral equivalence (403/403) + invariants                                                                     |
| **2. Semantic reordering of `arg_regs`**                     | **Partially**              | SSA turns “wrong register” into “wrong value ID,” which dominance checking can catch, but **the reordering logic itself remains**. Actual elimination requires function decomposition—each of the six branches performs its own `push`, while ownership of `arg_regs` remains at the top of the function                                                                                                  | First-layer dominance invariant (snapshots are immune to it)                                                          |
| **3. Span-keyed failure**                                    | **No**                     | SSA does not touch it at all. See “Additional Mechanisms for Span-Keyed Problems”                                                                                                                                                                                                                                                                                                                         | `test_release_plan_spans_consumed` in 07                                                                              |
| **4. Implicit ordering dependence**                          | **No**                     | See “`synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                 | Guaranteed by code structure and review; the original gate script was canceled under the user’s 2026-11-24 Decision D |
| 298-line `compile_pattern`                                   | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                             | —                                                                                                                     |
| 191-line `eval_const_expr`                                   | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                             | —                                                                                                                     |
| 75 `Instruction` variants                                    | No (+1, already landed)    | `Phi` was introduced in 7b.1a; under Option A it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                      | —                                                                                                                     |

### Register Allocator: Custom Implementation or Existing Crate?

**Verified facts (decisive):**

1. `Operand::Register(u8)` has **0 construction points throughout the repository**—the variant is no
   longer present in the `Operand` enum in `ir.rs` (deleted in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper limit of 255 (exceeding it
   reports E3014); `Operand::Value` is resolved by the 7b.4 allocator’s output `value_slots` to a
   frame slot (`>255` reports E3014; no mapping reports E3017 with the instruction span).
3. `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50 `translate_*`
   functions, with function bodies distributed across `101-1558`) emits
   `BytecodeInstruction::new(opcode, operands)`, where opcodes come from
   `src/backends/common/opcode.rs` (83 constants).
4. `src/backends/interpreter/executor/ops/` is the interpreter’s opcode-dispatch family.

**Conclusion:** the so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Evaluation of three options:**

| Option                                             | Evaluation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `regalloc` / `regalloc2` (from the rustc lineage)  | **Not adopted.** Both take rustc’s `Function` trait plus MIR’s `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would need to implement the complete trait set (CFG, liveness, spill slots, scratch), requiring **500+ lines of adapter code for zero benefit**—because there is no real register file to color. Moreover, rustc itself only uses linear scan at this point (when `enable-llvm` is disabled).                                                                                                          |
| `graph-alloc` family                               | **Not adopted.** The same reasoning applies, and the API is less stable                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| **Custom linear scan (simplified Chaitin-Briggs)** | **Adopted (landed in 7b.4).** What YaoXiang actually needs is to map each `ValueId` to a non-conflicting `u8` stack slot according to its live interval (`OperandResolver` already has a `u8` contract and the E3014 limit). Implement `src/middle/lower/regalloc.rs`: block-level `successors`, backward dataflow, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`; exceeding the limit returns `Budget`, which `finalize_code_body` reports as E3014 (with the declaration span) |

**Landing measurements (7b.4):** the two corpus cases that previously exceeded the limit (354 / 323
monotonic slots) use **15 / 24 frame slots** after allocation (344 / 304 values); the remaining
403/403 corpus cases are behaviorally equivalent. E3014 henceforth means only “post-allocation frame
slots >255.” Block-layout and liveness facts have been extracted into `src/middle/lower/liveness.rs`
(shared by value-slot allocation and value-release facts), with back-edge forms exposed through the
`wrapped` set. The `Phi` production batch must first re-measure `defining_block` (listed alongside
back-edge forms as a prerequisite). **Overflow handling:** the `u8`/255 limit is still treated as an
error by the budget gate—this document does not solve “the function has too few registers,” which is
a downstream consequence of `compile_pattern` recursion depth.

The dev-dependencies at `Cargo.toml:37-39` are only `criterion` / `proptest`; `[dependencies]`
contains no regalloc / petgraph / graphlib—introducing any crate would expand the dependency
surface.

### Local Release Facts (#614)

**Definition:** `Instruction::Drop { src: Operand::Local(slot) }` means “the holder of this local
slot will no longer read it after this point.” It is a **release fact**, not a claim that “the
object on this slot is destroyed at this instant.” The interpreter’s `DROP` is a no-op (the Nop
group in `src/backends/interpreter/executor/ops/control.rs`), so it has no effect on VM corpus
cases. AOT consumption handles it according to its own ownership model (release the slot’s current
object + write zero), on the premise that “the same slot is not read after its Drop.”

**Release-point criterion** (`build_release_plan` in `src/frontend/core/sema/layers/ownership.rs`):
every local binding has **exactly one** release fact across the entire IR—

- Ordinary binding: at the **exit of the scope in which it was declared**—when `walk_stmts` exits a
  scope, it assigns `VarOp::Drop` to that scope’s last statement’s `PlanId` (RFC-009 §RAII
  “automatic release at scope end”);
- `for` iteration variable: at the **end of each iteration** (SPEC syntax §3.9.1 “the binding
  created by that iteration is destroyed after each iteration ends”)—`walk_for` places both Declare
  and Drop inside the back edge; if the loop body is empty, it falls back to the boundary of the
  `For` statement itself;
- Formal parameters do not enter the plan (the caller releases them); moved bindings do not enter
  the plan (ownership has been transferred).

**A borrow token’s consumer is not a release boundary:** automatic borrowing (an `&T` argument)
creates a transient read token for the argument variable and registers a consumer at the call node.
Before the fix, `build_release_plan` also treated “the statement containing the token’s last
consumer” as a release boundary, causing a release every time a borrow was passed. Token liveness
serves only borrow-conflict detection (E2018/E2014) and does not participate in ownership release.

**Binding forms absent from the production surface:** destructuring assignment (`a, b = ...`) and
the iteration variable of `spawn for` currently have no release facts and are treated as leaks—they
did not have them previously either (not a gap introduced by #614).

**Landing measurements (#614):** across 233 corpus snapshots, `Drop %N` decreased from 1,156 to 802
(function bodies 1,147 → 793; the module-init section remains at 9); slots with two or more Drops
decreased from 199 to 0, and the maximum per slot from 15 to 1; each slot has exactly one release
fact in each complete IR. Seventy-eight IR snapshot files were regenerated; the difference for
`test_release_plan_spans_consumed` remains empty (D41/W1090). See
`src/middle/ir/tests/local_release.rs` for the criterion.

### Value Release Facts (#591)

**Definition:** `Instruction::Drop { src: Operand::Value(v) }` means “the IR will no longer read
this value after this point,” not “the object is destroyed at this instant.” AOT consumes it
according to its own ownership model (RC records one fewer owner; scalar paths remain NOPs); the
interpreter’s `DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so this fact
has no effect on VM corpus cases.

**Release-point criterion** (`plan_value_releases` in `src/middle/lower/release.rs`, issued
**before** slot allocation):

- The value is after its last use within the block;
- and the value **does not live beyond this block** (`v ∉ live_out[b]`)—a `Phi`’s `incoming` is
  recorded in the predecessor’s `live_out`, so it is not treated as a use inside the merge block;
- A `Ret` value escapes with the return and cannot be inserted after the terminal instruction, so no
  release is emitted when the terminal instruction is the anchor;
- Back-edge/use-before-def values (`Liveness::wrapped`) receive no whole-value release—a linear
  “last use” is not the last use on every path, and early release would be a silent wrong-value
  defect of class D.

**Explicit conservative boundaries where no release is emitted:** values with no users (dead
definitions); values used only as a `Phi` incoming value (the predecessor exit uses them, but the
successor block has no use point, so a safe landing point requires edge splitting); and `wrapped`
values.

**Insertion order:** `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (inserts
`Drop`, recompiles the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using old-to-new flattened
indices, and rebuilds blocks through `partition_blocks`) → `allocate_value_slots`. Insertion
precedes allocation because `Drop` is an ordinary use (`use_operands` includes `src`), and liveness
intervals and the backend therefore see the same facts. Jump targets must be recompiled after
insertion because the target is an **absolute index** in the function’s flattened representation
(the coordinate contract of `partition_blocks`).

**Landing measurements (#591 stage two):** across 232 snapshots, `Drop vN` increased from 1,802 to
2,737 (including 899 instructions in 67 multi-block functions); `locals_total` did not change (no
increase in frame slots); the corpus differential is empty at 412/412.

### Decomposition of `generate_call_expr_ir` (Landed in 7d.1)

Before decomposition, it was a single 920-line function (746 lines at the time of the audit; after
moving to `middle/lower/expr/call.rs`, 920 lines), handling six forms of call. The implemented shape
is:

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

**Two corrections to the assumptions in the old sketch:** ① The original design assumed that “SSA
has converged `arg_regs` to one `ValueId` per argument, and the six branches only push without
reordering”—this assumption does not hold in the current tree. C1 requires order preservation, so
the implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`), all contained in `CallArgs` rather than scattered across branches. ② The
original names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` / `emit_method_call` do
not match the six implemented names; this table is authoritative.

**Converged inline copies** (eliminated during the split rather than moved verbatim):
positional-argument evaluation 5→1, named-argument-to-slot binding 2→1, reconstruction in slot order
2→1, and positional/named index conversion 4→1.

**Assertion-based handling of “fill with 0” in 7d.2:** the three isomorphic `unwrap_or_else`
branches that emitted `Load 0` now return the existing `E3005`
(`ErrorCodeDefinition::ir_internal_error`), carried by `CallArgs::require_complete_slots` (not the
sketch’s `fill_missing`); the **only retained** zero value is the field of an empty `Pair(Int)()`
construction—this is legal zero initialization under SPEC §4.3, and the corpus case
`generic_constructor.yx` asserts `z.first == 0`.

**Criteria:** the purely moved portion has C1 snapshot zero-diff and byte-for-byte equality across
412 corpus cases; the assertion-based portion uses C4 (four new direct-drive cases, red with the old
implementation and green with the new one).

### Function-Value Conversion of Local Lambda Bindings (#599, Landed)

`f = (x: Int) => x + 1` is a **function-value binding**: the name’s static type is
`Fn{parameters, return position}`, and the call site invokes it indirectly as a function value. The
implemented form (`Assign` arm in `src/middle/lower/stmt.rs` and `src/middle/lower/expr/closure.rs`)
is:

- The lambda body is still lifted into a named function; recursive and static-call forms remain
  unchanged;
- The lifted function’s return position takes the **tail-value type of the function body** (RFC-010a
  rule ①: the function body’s value is the tail expression). An unannotated lambda previously always
  recorded `Void`, contradicting the `Int` of the body-tail `Ret`; when the tail-value type cannot
  be obtained consistently and deterministically, it remains `Void` and is not guessed;
- The binding site emits `MakeClosure` into that binding’s local slot and registers
  `Fn{parameters, return position}` in `local_fn_value_types` (`src/middle/lower/mod.rs`);
- The `Var` arm of `expr_value_type` uses this fact when sema’s local types have not converged, so
  the callee value of `CallDyn` has a concrete function-value type—AOT checks parameters and the
  return position item by item, and the value table does not record an unconverged type;
- The call site changes from a name-based `Call` to `CallDyn` (`is_static_fn_name` treats a local
  binding as a value).

**Boundary:** a local lambda binding with an explicit `Fn` annotation retains a static `Call` (the
return position is provided by the annotation). Some implementation headers
(`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`) have call-argument positions that differ
from the lifted function’s parameter positions; a static `Call` ignores extra positions, while
converting it to a function value would change the call contract and therefore falls outside this
criterion.

**Criteria:** `src/middle/ir/tests/local_lambda_value.rs` directly verifies the lifted function’s
return position, the `MakeClosure` landing point, and the types on both ends of `CallDyn` (direct
calls / use as arguments / nested calls / bindings inside lambda bodies); the corpus snapshot
`tests/yaoxiang/01-syntax/functions/lambdas.yx` was regenerated in the same commit, and the same
source is asserted successfully in both VM execution modes in
`src/middle/lower/expr/tests/closure.rs`.

### Completing Closure-Body Types for Returned Closures (#600, Landed)

`make: () -> ((Int) -> Int) = () => (x) => x + 1` previously had two type gaps in returned closures:
the value type of the last expression in the closure body (`closure_0`) was explicitly unknown
(`TypeRef("?")`), and the `MakeClosure` destination in the curry wrapper layer
(`make: () -> (Int) -> Int = { (x) => x + 1 }`) was also unknown. AOT rejects both “closure-body
value type is explicitly unknown” and “unsupported type” with a location, so `make()(2)` could not
produce usable IR. The root cause is that sema’s `local_var_types` is keyed by **name**, and
inferred parameters often remain at type variables; lowering itself knows the declared type of the
parameters (annotation / return-position inner Fn / sema’s lambda result type), but does not use it
for `Var` reads in the body.

The implemented form (`src/middle/lower/scope.rs`, `expr/closure.rs`, `stmt.rs`, `curry.rs`) is:

- **In-frame parameter-slot types** (`frame_slot_types`, slot number → `MonoType`): after
  `register_local`, the parameters of all six function-body forms register their declared types;
  only **real sources** (author annotation / declaration at the same position / sema’s lambda result
  type) are registered, and the `Int(64)` placeholder serves only frame layout and is not written to
  the value table. The frame boundary is saved and restored as a whole by `NestedBodyGuard`.
- **Upvalue capture value types** (`frame_upvalue_types`, upvalue index → `MonoType`): the
  environment operands at the closure-creation site (value-table type / outer-frame parameter-slot
  type / constant / global-slot declaration type) are finalized before `MakeClosure`, so
  `LoadUpvalue` in the body has a type fact; captures whose types remain undetermined remain
  explicitly unknown.
- **`Var` arm of `expr_value_type`:** sema is authoritative once converged; otherwise, the type
  ledger for the current frame is queried by **binding position** (slot number / upvalue index), so
  same-name shadowing does not mix types; only then does it fall back to #599’s local-function-value
  table and sema’s unconverged type. If no type can be obtained, the result is explicitly unknown
  and is not guessed.
- **Curry wrapper-layer return value:** the `MakeClosure` destination type = the next layer’s
  signature. The parameter table is provided by `curry_layer_param_types` (derived from the same
  source as the next layer’s `FunctionIR` `params`), and the return position by
  `MonoType::from(layer.return_type)`, so the value-table type agrees item by item with the next
  layer’s actual signature, and the callee value of `CallDyn` can be checked.

**Boundary:** closures that capture external values remain within AOT stage 2’s rejection surface
(environment pointers); this item only completes IR type facts. The **result type of calls inside a
closure body** still comes from sema’s call-site facts (the #593 surface). Parameters with neither
an annotation nor a declaration source (such as the free parameters of an unannotated local lambda)
remain explicitly unknown, and placeholders are not treated as types.

**Criteria:** `src/middle/ir/tests/returned_closure_body.rs` directly verifies the `Ret` value type
of a closure body, the function-value type of the `MakeClosure` destination, and the types on both
ends of `CallDyn` (parenthesized return / curry chain / two-level return / capturing function
parameters); `src/middle/lower/expr/tests/closure.rs` asserts that four forms behave identically in
Embedded and Standard execution modes; snapshot drift (`paren_return_fn`, `curry_value_fix`,
`closure*`, `generics/*`, and `imports`, among 15 cases) was regenerated in the same commit and
manually checked item by item: only explicit unknowns were filled in from existing sources, and no
instruction was rewritten.

### `synth.rs` Boundary: Turning an Implicit Callback into an Explicit Synthesized-AST Boundary

**Implemented form:** `src/middle/lower/synth.rs` is the only module permitted to construct
`ast::Expr` / `ast::Stmt` / `ast::Type` in L3/L4 production code. Pattern matching, read-only
queries, and test fixtures do not count as synthesis. The current production synthesis points are
spawn’s Lambda/Stmt and spawn-for’s Lambda, all of which pass through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field and is not
pretended to be consumed by AST helpers. It contains runtime environment operands and named-capture
names, which the caller explicitly supplies to `generate_expr_ir_with_env` alongside the synthesized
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

- spawn and spawn-for construct a `SynthEnv` and pass it explicitly into lowering alongside the
  synthesized Lambda; they no longer prewrite `pending_env_vars` / `pending_env_names`. The total
  environment-slot count is derived from `env_vars.len()`, and named upvalues are offset by the
  anonymous-prefix length; consequently, spawn-for’s anonymous iteration value, outer captures, and
  parameters each occupy their intended positions.
- Ordinary lambdas complete the environment from the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawns all traverse the same collector, while generator
  variables and nested parameters are excluded by lexical scope.
- The closure body registers `SynthEnv` as `BindingLocation::Upvalue` in the existing symbol table.
  Variable reads and namespace-shadowing queries share this lexical binding and no longer read
  `closure_captures`.
- A nested closure first reads the outer upvalue through `capture_operand`, then passes the value to
  the inner environment; an outer local slot with the same name is no longer mistaken for a captured
  value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates to that depth on exit,
  including early return through `?`, so capture bindings do not leak into later unrelated lowering.
- Sema’s expression-body function check parameterizes existing inputs with
  `body_stmts + expression_body + span`, calls `check_expr` directly, and reuses tail validation
  instead of synthesizing a Block/Stmt/Expr; there is no sema→middle/lower reverse dependency or
  additional architectural exception.
- SpawnFromList shares the `env + [anonymous item]` argument layout in Embedded and Standard, and
  injects upvalues from the same environment. The anonymous iteration value is fixed at env[0],
  named captures are read after the anonymous prefix, and parameters begin after the entire
  environment.
- Dual-runtime behavior tests explicitly invoke main() and, within spawn-for tasks, separately
  assert the item value without captures and the item-plus-outer-capture case; the no-capture form
  also covers the regression restoration introduced by 74febd1f. IR assertions and actual execution
  are recorded separately, and zero drift across the 403 existing corpus cases is not presented as
  behavioral coverage of this form.

**Criteria:** D22’s AST-synthesis boundary is guaranteed by code structure—L3/L4 production code
constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in `src/middle/lower/synth.rs`; pattern
matching, read-only queries, and test fixtures do not count as synthesis, and synthesis points
outside `synth.rs` are rejected by review. The original `scripts/ci/check-synth-boundary.py` and the
CI’s `synth-boundary` job were deleted under the user’s 2026-11-24 Decision D and are no longer
maintained as an automatic scanning gate: heuristic token scanning cannot cover arbitrary legal use
/ alias / re-export forms (and was bypassed by forms such as `pub type` re-exports even after
successive fixes), making its maintenance cost exceed its benefit.

D1/D2: `SynthEnv` and `BindingLocation` are both new internal types introduced in this batch, not
reused existing types. The former concentrates the producer-side environment operands, named
entries, and slot derivation into one explicit parameter. The latter promotes the former
`SymbolEntry.local_idx` to a distinguishable Local/Upvalue location. The alternatives—continuing to
pass three shared fields (which cannot prevent nested overwrites and erroneous residue), or passing
only `Vec<Operand>` (which cannot express the correspondence between the anonymous prefix and named
captures)—were rejected for correctness reasons. The new concepts are not synonymous with existing
AST or consumption-ledger structures and require no import aliases or conversion tables.

### Handling Span-Keyed Problems (the Part SSA Cannot Solve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism One: Consumption-Coverage Assertion (mandatory, lowest cost; superseded by a stronger
form on 2026-10-13).** 07 defines `test_release_plan_spans_consumed` (now settled by `PlanId`). The
original supplementary proposal in this document was to make it a **runtime count** rather than
merely a test; the implemented form is stronger—**a consumption ledger (`ConsumptionLedger<K>`) + a
sole settlement point (E-level `W1090`)**, with no new diagnostic code and no reliance on an
internal ir_gen counter to prove itself:

```rust
// Near ir_gen.rs:341
// Record how many plans typecheck handed over
self.release_plan_total = type_result.release_plan.drops.len();
// On each hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: E3xxx NLL release plan not consumed by IR */);
//   }
```

**Why this works:** a `drop()` instruction for a non-`ref` local is runtime-observable (destructor
side effects), but **“a Drop that should have been emitted was not emitted” may not immediately
crash under YaoXiang’s current value semantics and Arc/Rc model**—which is precisely why it was
silent. Counting turns “silence” into “detectability.”

**Mechanism Two: Change Span Keys to `DefId` or Explicit Plan IDs (**landed on 2026-10-13**: RFC-039
D20 / WBS 4.5 implemented this mechanism as the structural identity key `PlanId(u32)` + mandatory
consumption settlement; see [02](02-stage-contract.md) §2 “Implemented Form of Cross-Layer Contract
Keys” for the implemented shape).** The fundamental fix is **not to use Span as a key**. `Span` is a
source location and can drift because of macro expansion, `include`, and multi-file merging.
`FunctionIR` already has a `def: Option<DefId>` field (`ir.rs:677`), demonstrating that DefId is
available at the IR layer. **Design judgment:** introduce `PlanId(u32)` for `ReleasePlan` and
`overload_resolutions`, allocated by ownership / overload resolution when produced and matched by
`PlanId` when consumed by IR. **This belongs to the obligation ledger (`Obligations`) in 02 and
should be implemented together with [02](02-stage-contract.md), not in this document.**

**Mechanism Three: Definition-Order Dependence in `method_def_ordinals` (independent small item,
**landed on 2026-11-25**).** The field was originally a `HashMap<String, usize>` whose key was the
unqualified `"{type_name}.{method_name}"`; it assigned mixed `#N` names according to
definition-traversal order—if typecheck’s registration order differed from lowering’s definition
order, same-named methods could resolve to different targets. **Implemented form:** type checking
**produces the names once**, at the same point where it registers overload candidates:
`method_def_ir_names: HashMap<PlanId, String>` (bare names or mixed `#N` names), delivered to IR
generation through `TypeCheckResult`. The key is the **method declaration statement’s `PlanId`**
(the AST structural identity used by D20)—`DefId` is not allocated until the end of lowering in
`assign_defs`, so it does not exist on the type-checking side. Lowering only reads the name by
declaration identity, and **a miss fails loudly with E3005** (it does not fall back to the bare
name, because that would disguise “the definition name and call name have different sources” as a
runnable program). The mutable counter and its write site were deleted, leaving no second derivation
path for definition names.

### Tracking Hard-Coded Discards

`impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`) originally had three
hard-coded discards; after the 7e review, there are **two real losses + one false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                                                                                        |
| -------------------------- | -------------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Real loss:** the closure upvalue-slot count is reset to zero by a `.42` round trip; landed with v5 persistence (7e.1)                                                                                                                                                                                                                                                                  |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive:** the field has no producer or consumer, and the language layer has no throw/try/catch (RFC-030’s Option A once used `Throw` as a carrier but was not adopted; the option was deleted on 2026-12-04, and RFC-036 rejected the in-process catch boundary) ⇒ there is no “lost data”; it is a dead field, is not persisted, and **has been deleted (6753bbe, P10 S6.1)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Real loss:** the global table (names + types) is reset to zero by a round trip; landed with v5 persistence (7e.3), with `FunctionBody` and function signatures using the same `MonoType` (7e.4)                                                                                                                                                                                        |

**Criterion (Decision D52): an empty table without a producer is not lost data; it is a dead
path**—the same criterion as D32. Only a container with a producer that is not persisted constitutes
data loss. Therefore, `2312` / `2341` are included in P7 Batch e (7e); `2315` is not persisted and,
as a dead field, **has been deleted with P10 S6.1 (6753bbe)**; the remaining exception-family opcode
(`THROW`) was also deleted after review on 2026-12-04 (no producer). One version increment covers
both real losses (`VERSION` 4→5, D17); `.42` is a build artifact, and cross-version compatibility is
not a goal.

**The third format distortion in the same 7e batch:** the `.42` type-number table was irreversible
and collision-prone—`Int(64)` and `Float(32)` both used `9`, while `Float(64)` was read back as
`TypeRef("_")`. The number table was changed to be reversible and collision-free (7e.4), and the
writer now rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Ripple Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                                         |
| ------------------------------------------------------------------------- | --------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| Add `ValueId(u32)` type                                                   | File header (`ValueId` definition)            | New (**landed in 7b.1a**)                                                                                      |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**landed in 7b.1a**)                                                           |
| Add `Phi` variant to `Instruction`                                        | End of the `Instruction` enum (`Phi` variant) | **Variant +1** (**landed in 7b.1a**; the enum now has 75 variants)                                             |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | Field +1 (**landed in 7b.1b**)                                                                                 |
| Add `ValueInfo` structure                                                 | `ValueInfo`                                   | New (**landed in 7b.1b**)                                                                                      |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**landed in 7b.1b**, with the same shape as the existing accessors) |

The `pub use ...ast::Type` at the file header is **not modified by this document**—it is in the
scope of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **converged** single
type.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                            | Location                              | Nature                                                                                         |
| --------------------------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use the “expanded at runtime into Move” strategy | `127-554` (currently **66** variants) | Variant +1 or +0 (below)                                                                       |
| Add a `Phi` arm to `opcode()`                                                     | `558`                                 | Required (the `BytecodeInstr` match is exhaustive)                                             |
| Add a `Phi` arm to `size()`                                                       | `649`                                 | Required                                                                                       |
| Add a `Phi` arm to the decoding match in `From<BytecodeFile>`                     | `943-2350`                            | Required                                                                                       |
| Correct `upvalue_count: 0`                                                        | `2312`                                | Incidental fix in this document (in-memory format; persistence requires a version bump, below) |

**The bytecode shape of `Phi` requires a design decision.** There are two options (**design
judgment: recommend A**, for the reasons in “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded in `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the beginning of the block,
  selected by predecessor block index. **No opcode is added**, and the `.42` format does not change.
  The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode + predecessor-index encoding, with the interpreter maintaining register
  versions on jumps. **This requires changing the `executor/` state model + the `.42` format + the
  version number.** The only benefit is size.

The decisive reason for choosing A is that a `.42` format change would trigger version-number issues
and a full compatibility discussion, **while A’s size cost is irrelevant in interpreted execution**
(it executes Moves, not Phis).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*` functions, distributed across `101-1558`)

| Change                                                          | Location                                                                                                                         | Nature                                                                                               |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                                    | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add arm                                                                                              |
| `Instruction::Phi` translation arm                              | Inside the dispatch match, before `Free` (`533`)                                                                                 | New branch, expanded into a Move sequence (Option A)                                                 |
| Existing nine NOP degradations remain **in the same positions** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as nine instructions:** `655-657` covers two variants, and `658-660` covers four variants |

**SSA transformation does not reduce the NOP count.** These nine degradations reflect gaps between
IR expressive power and bytecode expressive power, and SSA transformation does not touch them.

#### `src/backends/interpreter/executor/`

With Option A, `executor/` requires **no changes**—`Phi` disappears during the `translator.rs` stage
before the interpreter can see it. **This is the second decisive reason for choosing A.**

`BytecodeInstr::Switch` has an active implementation at `executor/ops/control.rs:90`, but `ir.rs`
contains **no** `Switch` / `BrTable` / `JumpTable` variant whatsoever (all three names have zero
hits in `ir.rs`)—this is a **reverse gap**: the bytecode layer has instructions the IR layer cannot
produce. It does not affect this document, but it is recorded here because it shows that “IR →
bytecode” is not surjective.

The dispatch match at `executor/debug.rs:194` likewise requires no changes (under Option A, there is
no new opcode).

### Compiler Change List

**File by file, function by function.** All line numbers are the **starting points** of changes
(verified by measurement):

| No. | File                                                                      | Location                                                                         | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `src/middle/ir/ir.rs`                                                     | `Operand` enum definition                                                        | Add/remove `Operand` variants (**landed in 7b.1a**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                            |
| 2   | `src/middle/ir/ir.rs`                                                     | End of the `Instruction` enum (`Phi` variant)                                    | Add `Instruction::Phi` (**landed in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 3   | `src/middle/ir/ir.rs`                                                     | `FunctionBody::Code`                                                             | Add `values` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 4   | `src/middle/ir/ir.rs`                                                     | `ValueInfo`                                                                      | Add `ValueInfo` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 5   | `src/middle/ir/ir.rs`                                                     | `values()` / `values_mut()` accessors                                            | Add accessors (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 6   | `src/middle/ir/ir.rs`                                                     | `pub use ast::Type`                                                              | **Do not change `pub use ast::Type`** (in the scope of [03](03-type-unification.md); recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 7   | `src/middle/core/ir_gen.rs`                                               | `884-891` `next_temp_reg`                                                        | Return `Operand::Value`, increasing monotonically without rollback (**landed in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; an independent `next_value` counter was added, starting at 0 for each function body, and the three statement-level reclamations roll back only `next_temp`, not `next_value`)                                                                                                                                                                   |
| 8   | `src/middle/core/ir_gen.rs`                                               | `1954-1959`                                                                      | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 9   | `src/middle/core/ir_gen.rs`                                               | `3632-3638`                                                                      | **Delete** statement-level reclamation (including the `result_reg.is_none()` guard)                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 10  | `src/middle/core/ir_gen.rs`                                               | `4737-4742`                                                                      | **Delete** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 11  | `src/middle/core/ir_gen.rs`                                               | `1745-1759` / `1819-1822`                                                        | Replace with an RAII guard (`generate_method_ir`, entry at `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 12  | `src/middle/core/ir_gen.rs`                                               | `1858-1866` / `2026-2029`                                                        | Replace with an RAII guard (`generate_function_ir`, entry at `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 13  | `src/middle/core/ir_gen.rs`                                               | `2116` / `2180`                                                                  | Replace with an RAII guard (`generate_curry_innermost_func`, entry at `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 14  | `src/middle/core/ir_gen.rs`                                               | `2224-2229` / `2284-2288`                                                        | Replace with an RAII guard (`generate_curry_function_ir`, entry at `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 15  | `src/middle/core/ir_gen.rs`                                               | `2768-2777` / `2820-2851`                                                        | Replace with an RAII guard (`generate_anon_binding_ir`, entry at `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 16  | `src/middle/core/ir_gen.rs`                                               | `4686-4695` / `4767-4774`                                                        | Replace with an RAII guard (`generate_lambda_body_ir`, entry at `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 17  | `src/middle/core/ir_gen.rs`                                               | `1987-2000`                                                                      | Extract the E3014 check into `check_register_budget()` for shared use after `1798`/`2001` are unified                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 18  | `src/middle/core/ir_gen.rs`                                               | `1798`                                                                           | Change `take_cur_locals(param_types.len())` to `take_cur_locals(self.temp_high_water)`, eliminating inconsistent accounting                                                                                                                                                                                                                                                                                                                                                                                                |
| 19  | `src/middle/core/ir_gen.rs`                                               | `248-249`                                                                        | Delete the commented contract (now enforced by the type system) and replace it with a pointer to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 20  | `src/middle/lower/loops.rs`                                               | `generate_spawn_for_ir`                                                          | Change to call `synth::synth_closure` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 21  | `src/middle/lower/expr/spawn.rs`                                          | `generate_spawn_expr_ir`                                                         | Change to call `synth::synth_closure`; delete writes/clears of the shared pending fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                              |
| 22  | `src/middle/lower/expr/closure.rs`                                        | `generate_lambda_expr_ir`                                                        | Read `SynthEnv` from the arguments instead of `mem::take` on shared fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 23  | `src/middle/lower/{mod,scope}.rs`                                         | Symbol table and `NestedBodyGuard`                                               | Delete the `closure_captures` field; use `BindingLocation::Upvalue` lexical binding and depth-based restoration (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                       |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`                  | Variable and namespace queries                                                   | Replace `closure_captures.contains_key` with a lexical-upvalue lookup; unify capture materialization through `capture_operand` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                        |
| 25  | `src/middle/core/ir_gen.rs` (audit-time path)                             | `341` + `1942`                                                                   | ~~Add Span-keyed consumption counting~~ → covered by 4.5’s `PlanId` consumption ledger (read and accounting in one operation, settlement through W1090); 7c.2 verified zero triggers, with no code change                                                                                                                                                                                                                                                                                                                  |
| 26  | `src/middle/lower/{mod,stmt}.rs`; semantic side `sema/{checker,types}.rs` | `generate_method_ir`’s definition name + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**landed in 7c.3**: type checking produces the mixed name from the declaration `PlanId`, and lowering only reads it)                                                                                                                                                                                                                                                                                                                                                                 |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                          | Audit-time `ir_gen.rs:7269-8014`                                                 | Split into `CallArgs` + six `emit_*` functions (**landed in 7d.1**: `eb13cac`; the main function at `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                     |
| 28  | `src/middle/lower/expr/call.rs`                                           | Audit-time `ir_gen.rs:7838-7846`                                                 | Change the “fill with 0” fallback to return the existing `E3005` (**landed in 7d.2**: `e246d6d`; the legal empty-construction zero value is retained)                                                                                                                                                                                                                                                                                                                                                                      |
| 29  | `src/middle/lower/synth.rs`                                               | **New**                                                                          | Synthesized-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 30  | `src/middle/ir/verify.rs`                                                 | **New** (first layer of [07](07-equivalence-oracle.md))                          | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 31  | `src/middle/passes/codegen/translator.rs`                                 | Dispatch match                                                                   | Translate `Instruction::Phi` (**landed in 7b.3**: under Option A, expansion occurs at **block entry**—`plan_phi_edges` / `emit_phi_prologue` emit Move groups per predecessor, existing `JMP` instructions skip between groups, and incoming-edge jumps are redirected to `(predecessor, merge-block first instruction)`; the `Phi` arm of `translate_instruction` converges to an unreachable E8001 defensive arm—a single return position cannot hold multiple predecessor-dependent Moves, so reaching it fails loudly) |
| 32  | `src/middle/passes/codegen/operand.rs`                                    | `36-45` / `72-77`                                                                | Add the `Operand::Value` resolution arm; delete the `Temp` arm (`39-45`) (**landed in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; no mapping reports E3017 with the instruction span); deletion of the `Temp` arm was landed first in 7b.1a)                                                                                                                                                                                                                     |
| 33  | `src/middle/core/bytecode.rs`                                             | `127-554`                                                                        | **Unchanged under Option A** (`Phi` does not enter the bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 34  | `src/middle/core/bytecode.rs`                                             | `558` / `649` / `943-2350`                                                       | **Unchanged under Option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 35  | `src/middle/core/bytecode.rs`                                             | `2312`                                                                           | Correct `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 36  | `src/backends/interpreter/executor/**`                                    | —                                                                                | **Zero changes under Option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 37  | `src/middle/lower/regalloc.rs`                                            | **New**                                                                          | Linear-scan allocator (**landed in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` performs only interval and slot work, obtaining liveness facts from `liveness.rs`; it returns `value_slots` and `frame_slots = named_base + max_live`; exceeding the limit returns `Budget`, which `finalize_code_body` reports as E3014)                                                                                                                                                                     |
| 38  | `scripts/ci/check-synth-boundary.py`                                      | **Canceled**                                                                     | The boundary-sentinel script was canceled under the user’s 2026-11-24 Decision D and is not recreated                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 39  | `src/middle/lower/liveness.rs`                                            | **New**                                                                          | Sole implementation of block layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                 |
| 40  | `src/middle/lower/release.rs`                                             | **New**                                                                          | Value-release facts (#591): CFG liveness criteria, insertion, and jump-target recompilation; stage one covers straight-line subsets, and stage two extends them to the CFG                                                                                                                                                                                                                                                                                                                                                 |

### Backward Compatibility: Version Number of the `.42` Format

**Verified facts:** the on-disk `.42` format **already has a version-number
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` (“YXBC”) and
`VERSION: u32 = 4`, writes them in the header (`:342-343`), and validates them when reading
(`:454-467`, reporting “unsupported bytecode version” on a mismatch).

**Design judgment (a direct consequence of Option A):**

- `Phi` is expanded into a sequence of `Move` instructions at the `translator.rs` stage and
  **produces no new opcode**.
- The 83 constants in `opcode.rs` have **zero changes**, `opcode_name()` (`120`) is unchanged, and
  the decoding match (`bytecode.rs:943-2350`) is unchanged.
- The field layout of the `.42` format has **zero changes**, and `VERSION` remains 4. Old `.42`
  files can still be read by the new binary, and new `.42` files can still be read by the old
  binary. **SSA transformation itself does not require a version bump.**

**The only scenario requiring a version bump is the correction of `2312 upvalue_count`** (Decision
D17: correct it and handle it with the version bump): adding an `upvalue_count` field to
`BytecodeFunction` and having the encoder write it is a **new format field**, so `VERSION` is raised
from 4 to 5. The existing version check on the read side rejects old files according to existing
behavior—`.42` is a build artifact (`main.rs:671`), and cross-version read compatibility is not a
goal, so no additional migration mechanism is needed. The allocated but unused opcode values
(D32/D34’s `Switch` / `TailCall`) are reclaimed with the version bump.

## Implementation Notes

### Batch Strategy

Divide the work into four batches. **Every item within a batch has an independent commit,
independent criterion, and independent revert.** In the table below, “change item” refers to the
corresponding number in the “Compiler Change List” above.

| Batch       | Contents                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Change items                 | Criterion                                                                                                                                                                | Rollback point                                                                                                                                             |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batch a** | Eliminate multiple definitions: delete the three statement-level reclamations → replace six save/restore sites with RAII guards → unify accounting                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | 8-10 (first) → 11-16 → 17-18 | Deleting the reclamations: **C4** (behavioral equivalence + first-layer dominance invariants). RAII and accounting unification are pure moves: **C1** snapshot zero-diff | One commit per item; `git revert` provides the rollback                                                                                                    |
| **Batch b** | Switch to the SSA shape: `ir.rs` structural changes + temporary values changed to produce `Operand::Value` (mechanical replacement) → `Phi` arm in `translator.rs` (Option A) → linear-scan allocator. Within the batch, the WBS tasks run serially: 7b.1a (`Operand` variant convergence + `Instruction::Phi` introduction, **landed**) → 7b.1b (`FunctionIR` / `BasicBlock` / type-annotation fields, **landed**) → 7b.2 (`next_temp_reg` changed to produce `Operand::Value`, **landed**) → 7b.3 (`Phi` arm in `translator.rs` + population of `BasicBlock.successors`, **landed**) → 7b.4 (linear-scan allocator + deletion of the three statement-level reclamations, together with 7a.1, **landed**) | 1-5, 7 → 31-32 → 37          | **C4**: behavioral equivalence + all `verify_ssa` checks green + `.42` round-trip test                                                                                   | The `ir.rs` changes **must occupy one commit by themselves** (the type changes affect repository-wide compilation and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code change) → make `method_def_ordinals` read-only (the sentinel script was canceled under the user’s 2026-11-24 Decision D)                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 20-24, 29 → 25 → 26          | **C4**: behavioral equivalence; consumption counts trigger zero new diagnostics (otherwise a real mismatch exists)                                                       | Independent commit                                                                                                                                         |
| **Batch d** | Decompose `generate_call_expr_ir` + assertion-based handling of “fill with 0” (**landed**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | 27-28                        | Purely moved portion: **C1** snapshot zero-diff. Assertion-based portion: **C4** corpus differential + first-layer verifier                                              | Independent commit                                                                                                                                         |

**Three dependencies whose order within the batches cannot be exchanged:**

1. Batch a’s “delete reclamations” is placed after the `ir.rs` changes in Batch b (deletion of the
   three statement-level reclamations was landed with 7b.4 and the linear-scan allocator, with 7a.1
   executed in the same batch)—first make `next_temp` increase monotonically, so that `ValueId` has
   the semantic basis for “unique definition” (this semantics is established only after
   `next_temp_reg` starts producing `Value` in 7b.2 and the `Phi` arm is landed in 7b.3).
2. Batch b’s `Phi` arm must precede Batch d’s decomposition—otherwise the decomposition would move
   the old `arg_regs` ordering assumptions into the new file unchanged.
3. Batch d must come last—it depends on the first two batches having converged `arg_regs` semantics
   to “one independent `ValueId` per argument.”

**Position relative to RFC-039:** all four batches fall within **P7** of RFC-039, and the criterion
classification (`verify_loose` / `verify_ssa`) is established by P2. The batches are **serial** with
one another, but items 8-10 / 11-16 / 17-18 within Batch a have only ordering constraints and no
coupling.

### Hard Prerequisites

**Prerequisite One: Criterion Baseline.** The first-layer verifier’s `verify_loose` mode in
[07](07-equivalence-oracle.md) **must first pass on the existing non-SSA IR** before Batch a may
begin.

The reason is that SSA transformation uses C4 as its criterion (behavioral equivalence +
invariants). If the invariant verifier itself cannot pass on the existing IR before the
transformation, every acceptance step in Batches a–d lacks an executable criterion and can rely only
on corpus differentials—which are **precisely insensitive** to Defect Classes 1/2/3 (as demonstrated
by “Alternative A” in 07). **This is a genuine ordering constraint.**

**Prerequisite Two: Type-Representation Convergence.** [03](03-type-unification.md) must converge
`pub use ast::Type` at `ir.rs:3` and remove the `From<MonoType> for IrType` bridge at
`bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` would introduce a third set of type-compatibility
checks.**

### Rollback Strategy

- Every change is one independent commit, with `git revert` granularity equal to change-item
  granularity.
- The `ir.rs` structural changes in Batch b are the **only portion that cannot be rolled back
  incrementally** (type changes affect compilation throughout the repository). Therefore, they must
  **occupy one commit by themselves**, and Batch a must already have passed with a revertible
  baseline before that commit.
- **Do not use a feature flag.** The reason is that adding/removing `Operand` variants cannot be
  isolated by a runtime switch; a feature flag would cause CI to stop testing the other path over
  the long term—a recurrence of the “test wiring depends on human memory, and corruption occurs
  silently” problem recorded in RFC-039.

### Expectation Management: Net Increase of 900–1600 Lines

**This must be stated up front, or implementation will be interrupted by questions such as “why did
the line count not decrease?”**

| Item                                      | Line-count change                                                                                                                                                                           |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Starting point                            | `ir_gen.rs` **8,448**                                                                                                                                                                       |
| Delete three statement-level reclamations | **−15**                                                                                                                                                                                     |
| Replace six save/restore sites with RAII  | Net ±0 (the RAII guard definition adds about 20 lines, while use sites fall from 22 lines to about 12)                                                                                      |
| Modify `next_temp_reg`                    | +5                                                                                                                                                                                          |
| Decompose `generate_call_expr_ir`         | **+40–80** (signature and parameter-passing overhead for the six `emit_*` functions; this is the typical cost of a pure-move decomposition, and **decomposition increases the line count**) |
| Span-keyed consumption counting           | +15                                                                                                                                                                                         |
| Make `method_def_ordinals` read-only      | +20                                                                                                                                                                                         |
| New `synth.rs` file                       | +80–120                                                                                                                                                                                     |
| New `verify.rs` file                      | +400–600 (first layer of 07, within this document’s scope but counted separately)                                                                                                           |
| New `regalloc.rs` file                    | **+500–1000** (measured at 271 lines in 7b.4)                                                                                                                                               |
| **Total**                                 | **`ir_gen.rs` from about 8,448 to 8,600–8,800; including new files, a net increase of 900–1,600 lines**                                                                                     |

**The early expectation that “8,448 would become 5,000–6,000” was wrong**; measured extrapolation
produced the opposite result. The reasons must be explained:

1. **The core benefit of this document is not fewer lines; it is eliminating an entire class of
   defects that “fail incorrectly without reporting an error.”** The six manual save/restore
   operations (22 lines) become about 12 lines plus a guard type after SSA + RAII—**the code size is
   almost unchanged, but “forgot to restore” changes from a possibility into a compile error**.
2. **A pure-move decomposition necessarily increases the line count.** Splitting the 746-line
   `generate_call_expr_ir` into seven functions requires repeating signatures (the function already
   has `#[allow(clippy::too_many_arguments)]`, `7268`), `&mut self` bindings, and error propagation.
   **“Splitting files to reduce line count” is a misconception—it reduces cognitive load, not
   physical line count.**
3. **The new verifier and allocator are net line increases.** These two components (about 900–1,600
   lines) are precisely **the carriers of the benefit**.

**An honest statement of the net benefit:**

> In terms of line count, this document will most likely produce a **net increase**. The benefit
> lies in **verifiability**—turning defects that “fail incorrectly without reporting an error” into
> invariants that **fail the build when violated**. If line count were used as an acceptance
> criterion, this document would fail; the correct acceptance criteria are those in “Batch
> Strategy.”

**This stage intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see Prohibition Two in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is needed**—the legitimacy of the increase follows from
the separation-of-responsibilities argument: SSA transformation extracts “register allocation +
definition discipline” from lowering into independent modules, and the increased code size buys the
elimination of the two classes of manual discipline—six manual save/restore operations and
`arg_regs` semantic reordering—where misalignment produced incorrect values without errors.

## Key Decisions and Rationale

### Three Core Decisions

**Decision One: Temporary-Value Strategy—Delete the Three Statement-Level Rollbacks, Making Unique
Definition a Mathematical Consequence of Construction.** The current rollbacks (`1954-1959` /
`3632-3638` / `4737-4742`) exist to reuse temporary slots. Deleting them makes `next_temp` increase
monotonically, and each temporary slot naturally has exactly one definition point. Hand-copied
differences such as **“the criterion is the same, but the guard differs”** (`3632` has a
`result_reg.is_none()` guard and the other two do not) disappear along with them. The cost is
increased slot occupancy—`temp_high_water` already has a 255 upper-limit check (`1992-2000`) as a
backstop.

**Decision Two: Do Not Perform mem2reg; Perform Explicit Renaming Only.** The reasons are given
under “Value Identification”: YaoXiang’s `&` / reference / ownership semantics make “which slots may
be promoted to memory” a type-system problem that requires the converged type representation from
[03](03-type-unification.md). **Performing mem2reg before 03 would be guessing.** Explicit renaming
only requires changing the return-value semantics of one `next_temp_reg` and deleting three
rollbacks; it does not touch the control flow of any lowering algorithm.

**Decision Three: Adopt Option A for `Phi` (an IR-only pseudo-instruction expanded into a sequence
of Moves).** `executor/` and the `.42` format have **zero changes**, confining the regression
surface to L3. The decisive reason is that a `.42` format change would trigger version-number issues
and a full compatibility discussion, while A’s size cost is irrelevant under interpreted execution
(it executes Moves, not Phis). The cost is that `Phi` is not visible in `dump_bytecode` (when
entering the C1/C2 stages, note that the third layer in 07 compares it).

### Rejected Alternatives

**A. Decompose Everything at Once (simultaneously perform SSA + decomposition + the `synth`
boundary + the allocator). Rejected.** This violates 07’s core principle: criteria must be
classified by category. Mixing four batches into one PR combines pure-move changes with C4 changes,
making snapshot drift impossible to attribute—if a snapshot changes, it is impossible to tell
whether the decomposition moved something incorrectly or SSA changed it. **Rollback granularity
degrades from “change item” to “everything.”**

**B. Split the Files First and Optimize the Ordering Later. Rejected.** Splitting does not eliminate
any root cause: the six manual save/restore operations remain scattered across ten files, and
`arg_regs` semantic reordering still requires manual reasoning. Worse, **splitting first loses the
opportunity to “build the criterion before making the change”**—the split produces a large
line-level diff that mixes into the later SSA diff and invalidates review. This has the same root as
the eight orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78 tests that never
ran): **with the wrong ordering, every subsequent step accelerates from an already incorrect
foundation.**

**C. Introduce an Intermediate SSA Layer Without Changing Existing Lowering. Rejected, but recorded
as “a third path once considered.”** The shape preserves `ir_gen.rs` unchanged and adds a pass that
converts its non-SSA IR into SSA IR. Its **advantages** are that lowering is untouched and rollback
is easy. **Reasons for rejection**: (1) It does not eliminate the root cause of Defect Class 1—the
three statement-level reclamations remain in `ir_gen.rs`, and the six save/restore operations remain
separated by 59–161 lines. A conversion pass can merge multiple definitions into `Phi`, but **it
cannot fix “inner function names leak into the outer scope”**—that is a `cur_locals` save/restore
error occurring before the IR shape, invisible to a conversion pass. (2) It turns SSA into a second
representation—the repository already bears witness to three parallel type representations, while
this project’s core lesson is that **“boundaries exist only in human awareness.”** (3)
`verify_loose` becomes a permanent burden.

**D. Preserve the Status quo and Merely Add a Verifier. Rejected as the sole solution, but it is a
component of this document.** RFC-039 Alternative B reaches the same judgment: a gate can prevent
regression but cannot repair the status quo. **What D can do must nevertheless be stated clearly**:
D can **catch instances** of Defect Classes 1/2/3 (provided the verifier covers dominance, type
consistency, and inner isolation), but it cannot catch Defect Class 4 (`closure_captures` leakage),
which requires a cross-function liveness assertion beyond the function boundary of
`verify(&ModuleIR)`. **Therefore, D is not an alternative to this document; it is a prerequisite.**

## Known Limitations and Risks

### Risks

- **A net code increase of 900–1,600 lines** (new `verify.rs` / `regalloc.rs`). **This is not a risk
  point**—the 2026-10-03 decision canceled line-count / size gates, and the scale issue is addressed
  through separation of responsibilities (see Prohibition Two in [08](08-maintenance-mechanism.md)).
  The increase is justified by its replacement of the two classes of manual discipline—six manual
  save/restore operations and `arg_regs` semantic reordering—where misalignment produced incorrect
  values without errors.
- **The “unique definition” check in `verify.rs` is meaningless in the non-SSA shape**
  (`Operand::Local` permits multiple definitions)—07 records this limitation, and `verify_loose` is
  its degraded mode for this batch.
- **Deleting statement-level reclamation changes the temporary-slot allocation pattern** (executed
  in 7b.4, together with 7a.1): after the reclamations are deleted, slots are reused by the
  linear-scan allocator according to live intervals, so **the allocation result changes**—this is
  precisely why C4 must genuinely run against the full corpus; the measured 403/403 differential is
  empty.
- **`u8` / 255 slot limit:** the two corpus cases that previously exceeded the limit
  (`string_ops.yx` with 354 monotonic slots and `list_comp.yx` with 323) are compressed by the
  allocator to **15 / 24 frame slots**; the budget gate now reports E3014 only when the
  post-allocation result genuinely does not fit (with the function-body declaration span), rather
  than falsely rejecting based on the “cumulative temporary count.”
- **Advantages must be recorded alongside them:** turning “errors that cannot be tested” into
  “testable invariants”; no backend changes (`executor/` and `.42` have zero changes); no changes to
  `Instruction` semantics (all 76 → 77 variants are retained, and all 50 `translate_*` functions are
  retained); incremental delivery is possible (each item is independently revertible).

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D64) for the
> individual decisions. **This document leaves no pending items.**

## See Also

### Documents

- [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md) — overarching
  framework; four-layer model, criterion classification, and P1-P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard prerequisite**; definition of C4
  criteria, `verify_loose` / `verify_ssa`, three-layer criteria, and the limitation that snapshots
  are immune to `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard prerequisite**; convergence of three
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — `Obligations` ledger; ownership of the
  `ReleasePlan` `PlanId` transformation
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — eight orphan test trees; the counterexample
  of “creating the directory first and then failing to wire it up”

### Code Locations

**IR Definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` (in the scope of [03](03-type-unification.md))
- `src/middle/core/ir.rs:12-20` — 7 `Operand` variants
- `src/middle/core/ir.rs:47-533` — 76 `Instruction` variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (basis for the feasibility of the
  `PlanId` solution)
- `src/middle/core/ir.rs:689-719` — `all_instructions` and other accessors

**Defect Class 1 (Multiple Definitions and Save/Restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for seven nested-function-body
  entry points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — sole table-extraction + E3014 budget point
  (`MAX_REGISTERS = 255`); block splitting / slot allocation / table extraction combined
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only inside `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (sole producer of `value_slots` and
  `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level reclamation was
  deleted in 7b.4 and replaced with allocator-based slot reuse
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — target of the “jump target exists” invariant
  in 07

**Defect Class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  the clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill with 0” fallback

**Defect Class 3 (Span Keying)** — The following are **audit-time** evidence pointers (after the 4.5
key migration: the `release_plan` / `overload_resolutions` keys have been converted to `PlanId`, and
current pointers are in [02](02-stage-contract.md) §2 “Implemented Form of Cross-Layer Contract
Keys”; `method_def_ordinals` was eliminated in 7c.3 through mechanism three):

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write point of
  `method_def_ordinals` (key is the unqualified `"Type.method"`; **the field was deleted in 7c.3**,
  and this is audit-time evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — two fields in the propagation structures
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — `ReleasePlan`
  definition and production
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer propagation
- `src/frontend/core/typecheck/inference/expressions.rs:4366` / `statements.rs:2758` / `2857` —
  production of `overload_resolutions`

**Defect Class 4 (Implicit Ordering Dependence)**

- `src/middle/core/ir_gen.rs:4143` / `4245-4256` — AST synthesis and callback in
  `generate_spawn_for_ir`
- `src/middle/core/ir_gen.rs:6641` / `6698-6714` — the equivalent handshake in
  `generate_spawn_expr_ir`
- `src/middle/core/ir_gen.rs:6543` / `6571-6572` / `6589-6593` / `6600` — `pending_env_*` and
  `closure_captures`
- `src/middle/core/ir_gen.rs:6284` / **`458`** — two read points of `closure_captures`
- `src/middle/core/ir_gen.rs:510` / `1266` / `1399` — three other `ast::Type` constructions

**Downstream**

- `src/middle/core/bytecode.rs:127-554` — 66 `BytecodeInstr` variants
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule` (1,408
  lines)
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hard-coded discards (compare `2344` /
  `2347`); old audit records, with review conclusions in this document’s section “Tracking
  Hard-Coded Discards” (two real losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (bridge awaiting removal in
  [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — nine NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` upper
  limit of 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; the file contains 83 constants
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current Test State**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]` blocks, 0 `mod tests` modules
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, with 29 tests
  in total; `def_assign` / `local_slots` positively pin DefIds and slot naming, with no IR
  structural-invariant verification
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — four references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the final test in the file, which has 1,209 lines / 23
  `#[test]` functions in total)

**Engineering Configuration**

- `Cargo.toml:37-39` — dev-dependencies are only `criterion` / `proptest`; `[dependencies]` contains
  no regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans the `/rfc/draft`
  directory; this document is not in that directory and is referenced by RFC-039 and this
  directory’s index

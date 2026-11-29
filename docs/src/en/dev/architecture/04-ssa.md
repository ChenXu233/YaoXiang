# SSA-izing the Intermediate Representation

> **Companion design document.** This article is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, tiered acceptance criteria, and execution phase order are covered in the main
> RFC-039 document; see [the index for this directory](index.md) for the positioning of the
> companion documents.

## Positioning and Scope

This article addresses IR construction discipline at the L3 layer. For `src/middle/core/ir_gen.rs`
(8,448 lines), it proposes a construction method based on “one definition per value.” **The goal is
not to introduce a new instruction set, but to eliminate three categories of discipline defects that
produce no errors when they fail**:

1. Six manually managed register save/restore pairs separated by dozens of lines;
2. Semantic reordering of the shared `arg_regs` across six branches within `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This article is responsible for: changes to the IR form (`Operand` / `Instruction`), temporary value
allocation discipline, explicit cross-layer contracts, decomposition of call-expression dispatch,
and integration of the IR static verifier.

This article is not responsible for: convergence of type representations
([03](03-type-unification.md)), phase contracts and the obligation ledger
([02](02-stage-contract.md)), definition of equivalence criteria and gating
([07](07-equivalence-oracle.md)), frontend paradigms ([05](05-frontend-paradigm.md)), or cleanup of
dead-code and empty-headed design work ([06](06-cleanup-inventory.md)). This article repeatedly
cites conclusions from those documents without re-arguing them.

**Criteria categories** are executed according to **C4 (IR form changes)** in
[07 Equivalence Oracle](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, rather than exact equality of IR snapshots. SSA-ization necessarily changes the IR
form; forcing snapshot equality would encourage the team to weaken the criteria—the very trap
recorded in 07.

**Its position in the RFC-039 phase sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, with acceptance requiring behavioral equivalence and a green `verify_ssa`). The
implementation batch numbers within this article (batches a–d) are distinct from the ordering within
P7: the former is this article’s batching strategy, while the latter is RFC-039’s global phase
sequence.

## Feasibility Preconditions

**Verified facts.** The IR already possesses **all structural prerequisites required for SSA
construction**:

| SSA prerequisite             | Current repository state                                                                                           | Location                                                               |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------- |
| Explicit CFG                 | `BasicBlock { label, instructions, successors }`                                                                   | `BasicBlock` in `src/middle/ir/ir.rs`                                  |
| Explicit entry block         | `FunctionBody::Code { blocks, entry, locals }`                                                                     | `FunctionBody` in `src/middle/ir/ir.rs`                                |
| Nested scope information     | `LocalSlot::scope_depth` (`"0 = function parameter layer, used to disambiguate duplicate names in nested scopes"`) | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Three-address form           | 76 variants, 54 with `dst: Operand`, 3 with `dst: Option<Operand>`                                                 | `Instruction` in `src/middle/ir/ir.rs`                                 |
| Per-instruction span         | Every variant has a `span: Span` field                                                                             | Same as above                                                          |
| Annotatable value types      | `LocalSlot::ty: MonoType`                                                                                          | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Slot-count upper-bound check | Single point for table extraction and the E3014 budget gate (`MAX_REGISTERS = 255`)                                | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4 onward) |

**If these prerequisites were absent, the cost estimates in this article would be entirely
different.**

**The two decisive points are as follows:**

**First, SSA-ization does not add a capability; it removes a dependency on one.** Temporary slots
are currently **deliberately designed to be defined multiple times**—`generate_function_ir` and
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`, explicitly roll `next_temp` back in three places. The first step
of SSA-ization is to **delete these three rollbacks**, allowing `next_temp` to increase
monotonically. After deletion, **every temporary slot naturally has only one definition
site**—single definition changes from “a rule that must be checked” into “a mathematical consequence
of the construction method.” Batch a only converged the save/restore surface (see “Defect Class 1”);
the three rollbacks were removed with 7b.4 in batch b (the allocator took over slot reuse;
2026-11-22).

**Second, the slot-count upper bound is a hard check; deleting the rollbacks briefly caused the slot
count to run out of control (resolved in 7b.4).** The budget gate in `src/middle/lower/scope.rs`
reports E3014 when the count exceeds 255. After removing the three recycling points, running the
full corpus produced two corpus entries that crossed the limit and triggered
E3014—`src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; peak slot counts for the
remaining corpus entries rose from 51 to 211. **After 7b.4 landed**: the linear-scan allocator
reuses slots according to live intervals; the two corpus entries now use **15 / 24 frame slots**
(344 / 304 values), while the other 403 corpus entries remain behaviorally equivalent. From that
point onward, E3014 means only “frame slots after allocation exceed 255.”

**Taken together, these points mean**: lowering already maintains all bookkeeping information
required for SSA; it merely **recycles** that information. 7b.4 makes the allocator responsible for
slot reuse and removes recycling. The primary work of SSA-ization lies in splitting
`generate_call_expr_ir` and making cross-layer contracts explicit, not in building new IR expressive
power.

### Prerequisite: Unification of Type Representations

**Verified facts.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`; `LocalSlot::ty` (`ir.rs:656`)
uses `MonoType`. The third representation is `ir::Type` on the serialization side, bridged by
`impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **the IR contains two type representations simultaneously, and one of them directly
`pub use`s the AST type.**

SSA-ization must add a `Phi` variant, record a type for every SSA value (for the verifier’s “type
consistency” invariant in 07), and determine whether the types of the two predecessors at a CFG
merge point are compatible. **If type representations have not yet converged, SSA will require one
type-compatibility check per representation**—and the third representation will grow accordingly.

This is not a question of “which should be done first”; it is a question of **which ordering will
produce three sets of type-compatibility logic**.
[03 Type Representation Unification](03-type-unification.md) must first complete the convergence of
`pub use ast::Type` at `ir.rs:3` and remove the bridge at `bytecode.rs:2353`. Item 6 in the change
list explicitly records that `ir.rs:3` **is not changed by this article**.

## Current State: Four Classes of Defects

`ir_gen.rs` is not a file that is “ugly but functional.” It is a file that **bets correctness on
human line-by-line review**:

- The file contains **0 `#[cfg(test)]` blocks and 0 `mod tests` modules** (measured).
- `src/middle/core/tests/mod.rs` declares the `bytecode` / `def_assign` / `local_slots` modules,
  with 29 tests in total. Of these, `def_assign.rs` and `local_slots.rs` **positively** cover
  ir_gen’s DefId allocation and local-slot naming (at sentinel level), while the four references to
  ir_gen in `bytecode.rs` (`421` / `423` / `1028` / `1173`) are **all negative assertions**—“ir_gen
  does not emit,” “ir_gen does not construct either,” and “the ir_gen frontend does not construct
  the corresponding IR.”

In other words: ir_gen has 29 sentinel-level tests pinning down local behavior, but **has no IR
structural invariant verification**—dominance, single definition, jump targets, or type consistency.
None of the three modules declared in `middle/core/tests/mod.rs` positively asserts the overall IR
form.

This file also happens to contain several classes of defects that **compile successfully, pass all
checks, and still run, but produce incorrect values**. Their common property is: **failure produces
no error**.

This is where the highest risk lies. The problem is not that “the function is too long” or that “the
naming is confusing,” but that **none of the file’s core invariants has a machine-enforceable
mechanism**.

The contract “save before generating a nested function body, then restore afterward, or the inner
function’s names will leak into the outer scope” is enforced by the type system: `NestedBodyGuard`
in `src/middle/lower/scope.rs` exclusively holds `&mut` access to the generator, and frame removal
and restoration each have exactly one implementation (see “Defect Class 1”).

**Why a verifier alone is insufficient**: a verifier can **catch** these defects, but it cannot
catch their **causes**. The cause is not “a reviewer missed something,” but rather:

> **The current IR form itself permits a slot to be defined multiple times, and ir_gen’s temporary
> register allocator actively depends on this property.**

The concrete evidence is three statement-level register-recycling points (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`). At the end of every statement, they **roll `next_temp` back**
to the greater of “the last named slot” and `temp_floor`
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot is **written repeatedly within the same function body**, and the number and
order of writes, as well as live intervals, are determined entirely by the single manual decision of
**when to roll back**.

Under this form, “single definition” is not a rule that can be imposed incrementally; it **directly
conflicts with the register-allocation strategy**. SSA-ization is therefore not a matter of adding a
check to the existing code; it requires **replacing the allocation strategy that depends on multiple
definitions**. The good news is that the replacement cost is low—see “Feasibility Preconditions”
above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (Three Recycling Points Removed in 7b.4)

**Verified facts.** There are seven entry points that require save/restore before entering a nested
function body. Batch a (7a.2) converged them into one RAII guard: `NestedBodyGuard<'a>` in
`src/middle/lower/scope.rs` (`Deref`/`DerefMut` to the generator, with unconditional restoration in
`Drop`, and `#[must_use]`).

| Entry function                       | File                               | Guard form                    | Rollback scope                                         |
| ------------------------------------ | ---------------------------------- | ----------------------------- | ------------------------------------------------------ |
| `generate_method_ir`                 | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Slot table + span (three counters are not rolled back) |
| `generate_function_ir`               | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Same as above                                          |
| Nested function definition call site | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter`      | Slot table + span + three counters                     |
| `generate_lambda_body_ir`            | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_anon_binding_ir`           | `src/middle/lower/globals.rs`      | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_curry_innermost_func`      | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_curry_function_ir`         | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                          |

- Frame removal occurs only in the two constructors (`enter` / `enter_decl`), while restoration
  occurs only in `Drop`. The guard exclusively holds `&mut` access to the generator during its
  lifetime, leaving no second `&mut` available in scope; `?`/early return always restores through
  `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`. From 7b.4 onward,
  `next_temp_reg` maintains only the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was removed with the three recycling points).
- `enter_decl` does not roll back the three counters: after a function/method body returns to the
  module initialization flow, subsequent definitions continue from the child body’s final value
  number. This is the C1 zero-snapshot-drift constraint and the convention that the declaration
  surface rolls back only the table.

**Unified convention and single budget point (from 7b.4 onward)**: `finalize_code_body` in
`src/middle/lower/scope.rs` is the only table-extraction and budget point. It extracts the table
according to `frame_slots = named_base + max_live`; an out-of-range condition reports E3014 with the
function-body span; `MAX_REGISTERS = 255` is defined in exactly one place in the repository. All six
function-body forms—function, method, lambda, anonymous binding, intermediate curry layer, and
innermost curry layer—finalize through it, so no second convention exists for “how many slots a
function body should have.”

**The three statement-level recycling points were removed (7a.1 landed with 7b.4, 2026-11-22)**:
recycling had previously been hand-copied in three places—`generate_function_ir` /
`generate_block_ir` (with a `result_reg.is_none()` guard) / `generate_lambda_body_ir`. Once the
allocator took over slot reuse, recycling degenerated into an identity operation, so even the
guards, `temp_floor` / `saved_temp_floor`, and the loop-entry/exit bookkeeping in `loops.rs` were
removed. Module init / top-level statements still use the old monotonic-slot path with
`value_mode=false` (without running the allocator); their slot numbers/table lengths shift with the
number of named slots in the function body (three snapshots measured; behavioral equivalence is
covered by 403/403).

**Consequences (current form)**: the guard exclusively holds `&mut`, restoration has only one
implementation in `Drop`, and there is no writable location where a restore can be forgotten. The
temporary-slot dependency on “one slot defined multiple times” has disappeared with the removal of
recycling—value slots are reused by the linear-scan allocator according to live intervals, and
`verify_ssa`’s single-definition criterion now has a construction-side foundation.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified facts (as of the audit point; current locations synchronized with the batch c split in
7c).** `generate_call_expr_ir` now resides in `src/middle/lower/expr/call.rs` (split out of
`src/middle/core/ir_gen.rs`, which no longer exists), as a single function. Its signature accepts
`func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span` /
`call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is the
decision-consumption key from RFC-039 D20). Internally, multiple branches share the same
`Vec<Operand>` and perform **semantic rewriting** (the line numbers below are from the audit-point
version; after the split, locate by symbol):

| Line        | Semantics                                                                                                                                            |
| ----------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- |
| `7395`      | Namespace call: flatten by `slots`, then recollect—named-argument reordering                                                                         |
| `7724`      | Struct construction: unwrap `final_args` slot by slot, then recollect—field reordering                                                               |
| `7835-7848` | Function call: named-argument reordering; `7838-7846` **adds a new register with value 0** for missing slots (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—clone before emitting instructions                                                                |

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

The comment on `7835-7848` states: “Uncovered slots: keep them absent and have the type-checking
stage report E1010. For runtime safety, fill in 0 (the normal path never reaches here).”

**Current state of named arguments (after narrowing in 4.9.9)**: before reordering, named arguments
are bound according to the **declaration-time formal-parameter name table**—the shared criterion
`arg_binding::bind_args_to_params`. On the IR side, the name table is obtained through
`lookup_param_info`, sourced from this unit’s `fn_param_names`, cross-unit method candidate groups
(`method_param_info`, queried using the qualified name from `method_dispatch_name`), and the module
export surface. Cross-unit method arms without overload resolution do not carry named arguments (the
old behavior silently dropped them; this known gap is recorded in 09 under 4.9.9 → 4.9.10). The
“fill with 0” behavior in the table above remains a runtime safety net for positional arguments and
fallback arms; it is unreachable on the normal path.

**This design has two risks**:

1. **Misalignment reports no error, only an incorrect value.** Each of the six branches determines
   the final order of `arg_regs`; an incorrect ordering assumption in any one of them does not
   panic.
2. **Normalized snapshots are immune to this defect.** 07 already records this limitation: after the
   snapshot tool renames temporary values by first-occurrence order, “the third argument should have
   used the fifth register” is identical in the snapshot. **This class of defect has no
   snapshot-level criterion even during C4.**

**Additional verification: the struct-construction path has no duplicate-slot guard when
reordering.** `final_args` at `7724` is filled by “positional arguments first, then named arguments
overwrite by field name,” and **there is no duplicate-slot check such as `slots[idx].is_some()`
before overwriting**—unlike the namespace path at `7381`. When a named argument silently replaces a
positional argument, there is no panic and no diagnostic. Furthermore, the **argument evaluation
order** (source order) diverges from the final `arg_regs` order (field declaration order). **The
assertions added in 7d.2 cover only the three “missing slot” cases and do not cover duplicate
slots**—named arguments in struct construction can still silently overwrite positional arguments.
This branch is reachable only in a state where “type checking has reported an error, but IR is still
generated”; the shared criterion rule ③ on the type-checking side (`bind_record_ctor_args`) rejects
such input with E1111. This gap is recorded in the “7d legacy” section of [09](09-execution-wbs.md)
and is not closed with 7d.

### Defect Class 3: Silent Failure of Span-Keyed Cross-Layer Contracts (**Eliminated**, 2026-10-13 / RFC-039 D20, WBS 4.5)

**Verified facts (at the audit point).** The repository has **two** span-keyed cross-layer
contracts:

| Contract               | Declaration                                                                                                                            | Production                                                                                                                      | Propagation                                                                          | Consumption                                                                                                                |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                              | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (dispatches `walk_stmt` by statement identity)             | `typecheck/types.rs:38` ← passed by `checker.rs` ← `ir_gen.rs:360` (clone read site) | `ir_gen.rs:3103` (`ReleasePlan::consume`, sole entry point; settlement-complete marker `:1095`)                            |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger in one structure, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only passes it through and merges it) | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held as an ir_gen field        | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement-complete marker `:1097`) |

The form at the audit point (`ir_gen.rs:1942`, **now nonexistent**) was:

```rust
// NLL Release: insert Drop instructions at statement boundaries
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

`if let Some`—**if the lookup fails, it simply fails: there is no else branch, no assertion, and no
counter**. If the span is computed differently on either side, the **Drop instruction silently
disappears, with zero errors**. The Drop sequence of refinement types is a core carrier of this
project’s ownership semantics (`ownership.rs:26-32` describes it as the “precise NLL release plan”),
yet its lowering was silent.

`7420` / `7493` use the same pattern (`if let Some(mangled) = self.overload_resolutions.get(span)`),
causing overload resolution to fall back to the default binding.

**Disposition (landed in 4.5)**: both keys were changed to the structural identity `PlanId`, and
consumption **records the hit at the same time as the read** (the read and accounting occur in one
call). A nonempty difference is reported at the sole settlement point as an **E-level `W1090`**—“not
found” is no longer silent. See [02](02-stage-contract.md) §2 “Landing Form of Cross-Layer Contract
Keys” for the implementation form and criteria; these line numbers (`1942` / `7420` / `7493`) are
retained as audit-point evidence and are not current pointers.

> **`method_def_ordinals` is not span-keyed (eliminated in 7c.3).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the definition traversal order
> of `base_name`. Its risk was **a different kind of dependency: definition order**—if generation
> order differed from type-check registration order, the same function name could resolve to a
> different target. See mechanism three in “Additional Span-Keyed Mechanisms”: definition names are
> produced once by type checking from declaration identity, and lowering only consumes them.

### Defect Class 4: Implicit spawn/lambda Handshake (Eliminated in 7c.1)

**Eliminated.** spawn and spawn-for previously required the caller to write `pending_env_vars` /
`pending_env_names` first, after which a synthesized Lambda would consume them; closure bodies
separately relied on `closure_captures` to determine whether a variable was read as an upvalue.
Three fields bet correctness on call order and manual cleanup: a nested synthesized closure could
mistake an outer local slot with the same name for a captured value, and early return from
closure-body generation could leak capture state into subsequent unrelated lowering.

7c.1 converged synthesized AST onto `middle/lower/synth.rs`, replacing the three shared fields with
an explicit `SynthEnv` and registering named captures as lexical upvalues. On exit from a nested
frame, the state is restored according to symbol-table depth, and error paths no longer leave
capture state behind. See the “`synth.rs` Boundary” section for the resulting structure.

### What SSA Will Not Solve (Honest Accounting)

| Problem                                                               | Location                                                                                                                                   | Why SSA does not solve it                                                                                                                                                                                                                         |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `compile_pattern` complexity                                          | `ir_gen.rs:5390-5687`, **298 lines**, recursively calls itself 4 times (`5473` / `5504` / `5619` / `5640`), external call site `5270`      | The dispatch complexity of pattern matching (union payloads / tuples / structs / literals / nesting) is **inherent to the algorithm**. SSA only turns guard-generated `JmpIfNot` instructions into `Phi`; it does not reduce the number of guards |
| `eval_const_expr` complexity                                          | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                    | The expression coverage of constant folding is unrelated to SSA                                                                                                                                                                                   |
| Span-keyed failure (**eliminated**)                                   | Audit point: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`)—after 4.5, `PlanId` keys + mandatory consumption settlement | **SSA does not touch this layer at all** (the conclusion is unchanged). It was solved independently by the obligation-ledger mechanism in [02](02-stage-contract.md); see mechanism two in “Disposition of the Span-Keyed Problem”                |
| Number of `Instruction` variants                                      | 75 (`Instruction` enum in `ir.rs`; includes `Phi` introduced in 7b.1a)                                                                     | SSA adds `Phi`, for a **net change of +1** (already landed). A variant either maps to a bytecode opcode or is degraded to NOP; SSA does not reduce it. Under scheme A, `Phi` is an IR-only pseudo-instruction and adds no opcode                  |
| Definition-order dependency in `method_def_ordinals` (**eliminated**) | Audit point: `ir_gen.rs:224` / `369` / `1692-1702`; see mechanism three in “Additional Span-Keyed Mechanisms” for the 7c.3 implementation  | Similar to span-keyed contracts but with a different cause; definition names are now produced by type checking from declaration identity, and lowering only reads them                                                                            |

## Target Design

### Definition of the SSA Form

**Design judgment.** The target form is as follows.

#### How the `Operand` Variants Change

The `Operand` enum in `ir.rs` has 5 variants. **Repository-wide measurements** (hit counts summed
per file using `git grep -c`, over the full `src/` tree including tests; construction-site counts
refer to value-position constructions):

| Variant             | Repository-wide measurement                                                                                                                                                                         | Disposition                                                                                      |
| ------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| `Const(ConstValue)` | 35 files / 148 hits                                                                                                                                                                                 | **Retained**, unchanged                                                                          |
| `Value(ValueId)`    | 7 files / 26 hits; when introduced in 7b.1a there were **0 production construction sites**; from 7b.2 onward, `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)      | **Retained** (introduced in 7b.1a)                                                               |
| `Local(usize)`      | 29 files / 417 hits                                                                                                                                                                                 | **Retained but semantics split** (see below)                                                     |
| `Arg(usize)`        | 8 files / 11 hits                                                                                                                                                                                   | **Retained**, as an implicit definition at function entry (arguments are definitions in block 0) |
| `Global(usize)`     | 16 files / 26 hits                                                                                                                                                                                  | **Retained**, unchanged                                                                          |
| `Temp(usize)`       | **0 construction sites** (its handling arms exist only in `OperandResolver::to_reg` and `is_register` in `codegen/operand.rs`, and are removed along with the variant)                              | **Removed** (dead variant, 7b.1a)                                                                |
| `Label(usize)`      | **0 construction sites**                                                                                                                                                                            | **Removed** (dead variant, 7b.1a)                                                                |
| `Register(u8)`      | **0 construction sites** (the comment at the original variant declaration said “Added for codegen,” but codegen uses `OperandResolver` in `codegen/operand.rs` and does not construct this variant) | **Removed** (dead variant, 7b.1a)                                                                |

`Local(usize)` is split into two variants because it currently **carries two mutually exclusive
semantics simultaneously**—“the storage location of a named variable” (which may be written multiple
times) and “a compiler temporary register” (which should be written only once):

```rust
pub enum Operand {
    Const(ConstValue),
    /// SSA value: densely numbered within a function, with a single definition
    Value(ValueId),
    /// Storage slot for a named local variable: addressable and allowed multiple definitions (non-SSA portion)
    Local(usize),
    Arg(usize),
    Global(usize),
}
```

`ValueId` is a new `u32` type (`#[derive(Copy, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]`),
densely numbered within a function, **incrementing monotonically and never rolling back**. The split
and `ValueId` landed in 7b.1a (the `Operand` enum in `src/middle/ir/ir.rs`); the production side—the
`next_temp_reg` change to produce `Operand::Value`—landed in 7b.2 (see “Value Identification”
below).

#### `Phi` as a New `Instruction` Variant

```rust
/// Merge point: each predecessor basic block supplies one definition of the value
/// incoming is sorted in ascending order of predecessor block label (guaranteed at construction to facilitate normalization)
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
3. All `incoming` values have the same `MonoType` (**depends on the type representations having
   converged in 03**).

**Implementation status of `verify_ssa` (the first three constraints were completed in 7b.1b)**:
constraints 1 and 2 require the value table and block-level CFG, and landed in **7b.1b** as two
criteria: “block-level predecessor count” and “predecessor label set.” The predecessor set is
inferred from `BasicBlock.successors` (`block_predecessors` in `src/middle/ir/verify.rs`); a count
mismatch reports only the count, while a set mismatch reports only the set, so the same defect is
not reported twice. The type consistency of each input landed concurrently. Its values come from the
value table `values[v].ty`, **reusing the existing `types_compatible`** (no third type-compatibility
check was introduced; convergence of the type representation remains “Prerequisite Two (hard)”; even
then, `ValueInfo::ty` remains `MonoType`). The violation category for all three criteria is
`InvariantKind::PhiConsistency`.

**Three forms where the type is unavailable (explicitly registered; never silently accepted)**: an
empty value table means the basis for judgment does not exist (the constant form for module init /
top-level statements, on the `value_mode=false` path); a nonempty value table with an out-of-range
`ValueId` is a violation; a non-`Value` operand (`Const` / `Local` / `Arg` / `Global`) has no
value-table type source and is not judged.

**Measured prerequisite (fulfilled in 7b.3)**: before 7b.3, every production construction of
`BasicBlock.successors` in the repository used `Vec::new()` (block-level predecessors were always
empty, and the predecessor-count and predecessor-set criteria were then covered only by synthetic
fixtures). **From 7b.3 onward**, block-level `successors` are populated for real by
`partition_blocks` in `src/middle/ir/ir.rs` at every production construction site (`lower`: 6;
codegen synthetic function body: 1; all use this sole entry point). Lowering products now contain
multi-block loop/branch regions, double edges, and back edges, so the predecessor-count and
predecessor-set criteria operate on real IR data—a direct-drive test on actual lowering output pins
down the registration-to-consumption loop. The production construction sites for `Phi` remain at 0
(production belongs to a later batch); once implemented, they will be directly constrained by this
criterion.

7b.1a only introduced the variant: lowering production construction sites were 0 (and remain 0;
production belongs to a later batch). The consumption side in `translator.rs` landed in **7b.3**:
under scheme A, `Phi` is expanded at block entry into a sequence of `Move` instructions (each group
is placed at the entry of the merge block, existing `JMP` instructions skip between groups, and
incoming-edge jumps are redirected to the start of the corresponding group). The `Phi` arm of
`translate_instruction` is an unreachable E8001 defensive arm (`executor` never sees `Phi`).

**Disposition of the guard issue at `3632-3638`**: the current recycling in `generate_block_ir` has
an `if result_reg.is_none()` guard (`3626-3631` comment: the expression-operand block may have outer
sibling argument temporaries that remain live across blocks). After SSA-ization, this guard is **no
longer needed**—because temporary values are no longer rolled back, a sibling argument that remains
live across blocks holds its own `ValueId` and is unaffected by a rollback. **This is a place where
SSA-ization can genuinely simplify the code, rather than merely renaming it.**

### Value Identification

**Design judgment**: do not perform mem2reg, do not use virtual register numbers, and **perform
explicit renaming only**. The reasons are:

- YaoXiang’s `&` / reference / ownership semantics make “which slots can be promoted to memory” a
  **type-system problem**, not a CFG problem. It has been verified that `ir.rs`’s
  `LocalSlot::ty: MonoType` carries complete type information, but determining “whether this
  `MonoType` can be promoted to memory” requires the converged type representation from 03 and
  coordination with refinement-type rules. **Performing mem2reg before 03 is guessing.**
- Explicit renaming only requires changing the return-value semantics of one function
  (`next_temp_reg()` in `src/middle/lower/scope.rs`) and deleting three rollbacks. It **does not
  touch the control flow of any lowering algorithm**.

The value-table form (**landed in 7b.1b**): `FunctionBody::Code` gained `values: Vec<ValueInfo>`,
where

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (from the eliminated named slot); None means a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // Label of the basic block in which the value is defined
}
```

The accessors have the same shape as existing accessors (`impl FunctionIR` in
`src/middle/ir/ir.rs`): `values()` is read-only and returns an empty table for TypeDecl (mirroring
`locals()`); `values_mut()` is mutable and panics on TypeDecl (mirroring `blocks_mut()`).

**Production form (landed in 7b.2)**: `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` in the current function body’s value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The itemized implementation is:

- **Counter isolation**: `ValueId` is issued by an independent `next_value: u32` counter. It starts
  at 0 for each function body, increases monotonically, and never rolls back. `NestedBodyGuard`
  saves and restores it together with the value table (one set per function body). The three
  statement-level recycling points only roll back `next_temp` (slots) and do not touch `next_value`;
  curry layers reset it at each layer (one `FunctionIR` per layer). Module init / top-level
  statements have no value table—when `value_mode=false`, `next_temp_reg` degrades to the old
  `Local` slot allocation, leaving the init sequence unchanged.
- **Type source** (uses only information already available during lowering; no new type decision
  engine): literals use `ConstValue::mono_type()` (with verify’s constant-type mapping converged to
  a single source); variables/calls query the type-check result and the bound function’s return type
  at the `generate_expr_ir` entry point; comparison/logical/string-family/forward-propagation cases
  are completed according to instruction semantics when the function body is finalized. When
  unavailable, the result is an **explicit unknown `MonoType::TypeRef("?")`** (no silent `Int(64)`
  placeholder; `LocalSlot.ty` is never read). Across 232 snapshots: 9,425 values, of which 7,080
  have real types and 2,345 are explicitly unknown (24.9%), concentrated in
  call/field/index/container-construction forms.
- **defining_block**: taken from the current block label during generation. **Block splitting landed
  in 7b.3** (the real lowering `while` body consists of multiple blocks), but the field still uses
  the generation-time `cur_block_label` (currently always 0), so it remains inconsistent with the
  actual definition block. The 7b.4 regeneration of 232 snapshots did not change this field (the
  `@block` entry in the `values` section did not drift); correcting it must happen in the same batch
  as regenerating the `values` section, and is **explicitly handed over to the `Phi` production
  batch**.
- **debug_name**: all `None` (named variables remain `Local` values and are not migrated to the
  value table).
- **Indexing**: `value_slots: Vec<usize>` (index = `ValueId`) has the same indexing as `values` and
  records the value-to-frame-slot mapping. From 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`); codegen’s `OperandResolver` only consumes it and does not
  allocate.

`values` and `locals` coexist: `locals` carries addressable named variables (which may be defined
multiple times), while `values` carries single-definition SSA values. **The existence of `locals`
does not violate SSA**—it is the “storage” portion outside SSA (LLVM’s alloca model).

**Normalization with `LocalSlot::origin`**: the two are **different dimensions** and must not be
conflated. `LocalSlot::origin` is the **slot-identity** field landed on the origin side in 2.1.4 and
records the generating `FrameId` of the slot; it answers “which frame owns this slot.”
`ValueInfo.defining_block` answers “in which basic block is this SSA value defined?” Value identity
belongs to `ValueInfo`; slot identity belongs to `LocalSlot::origin`. 7b.1b only added the value
table and **did not change `LocalSlot::origin`** (verified: no changes).

#### Change-Volume Estimate

| Item                                                             | Estimate                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| ---------------------------------------------------------------- | ------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `next_temp_reg` modification                                     | ~15 lines                             | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Delete three statement-level recycling points                    | −15 lines                             | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| Converge six save/restore pairs into RAII                        | Net ±0 lines                          | See “Item-by-Item Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| `ir.rs` structural changes                                       | +120–180 lines                        | `ValueId` / `Phi` / `ValueInfo` / value table; **the first two landed in 7b.1a and the latter two in 7b.1b** (measured: `src/middle/ir/ir.rs` 7b.1a +37/−3, 7b.1b +36/−0 ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` 7b.1a +63/−14, 7b.1b +162/−13 ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| Add `Phi` arm to `translator.rs`                                 | +25–40 lines (pending 7b.3)           | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| `executor/`                                                      | **No changes**                        | Scheme A: `Phi` is an IR-only pseudo-instruction expanded into a Move sequence in `translator.rs`; it does not enter bytecode (decision three)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| Call sites changing temporary values to produce `Operand::Value` | Mechanical replacement (pending 7b.2) | **Measured** (`git grep -c` summed per file over the full `src/` tree including tests): `Operand::Local(` appears 415 times across 28 files, including 332 times across 14 files in `src/middle/lower/`; the single production point for temporary values is `next_temp_reg`. **7b.2 measurement (retest against the baseline revision and net landed volume)**: 140 call sites of `next_temp_reg()` across 14 files; the `result_reg: usize` parameter chain spans 35 functions + 3 `Option<usize>` result slots; `Operand::Local(` occurs 342 times in `src/middle/lower/`; the source diff across `src/` totals +23,319/−12,495, of which regenerating 232 IR snapshots accounts for +21,866/−11,950, while source and tests net +1,453/−545 (mechanical replacement, normalize rendering, mono projection, and six direct-drive tests; this also includes five error-code artifacts committed alongside the diff) |

### Item-by-Item Disposition Table

| Defect class                                                    | Eliminated by SSA?         | Disposition                                                                                                                                                                                                                                                                                                                                                                                                                      | Criterion                                                                                                          |
| --------------------------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| **1. Multiple definitions and manual save/restore**             | **Yes (resolved in 7b.4)** | Seven nested function-body entry points were consolidated into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and the counters), turning “forgot to restore” into a compile error; the three statement-level recycling points were removed with 7b.4 (the allocator reuses slots according to live intervals), and temporary values no longer occupy `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose`/`verify_ssa`                                        |
| **1b. Inconsistent conventions**                                | **Yes (landed)**           | Unified in `finalize_code_body` in `src/middle/lower/scope.rs`: the table is extracted according to `frame_slots`; the E3014 budget check occurs at the same point as extraction and includes the function-body span; all six function-body forms are covered; `MAX_REGISTERS` is defined in exactly one place in the repository                                                                                                 | Corpus differential + zero snapshot drift                                                                          |
| **1c. Criteria for the three statement-level recycling points** | **Yes (landed in 7b.4)**   | The three recycling points + the `result_reg.is_none()` guard in `generate_block_ir` + `temp_floor` bookkeeping were deleted; slot reuse is now owned by the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                                                     | C4: behavioral equivalence (403/403) + invariants                                                                  |
| **2. Semantic reordering of `arg_regs`**                        | **Partial**                | SSA turns “using the wrong register” into “using the wrong value ID,” which can be caught by dominance checks, but **the reordering logic itself remains**. Actual elimination depends on function decomposition—each of the six branches pushes independently, while ownership of `arg_regs` remains at the top of the function                                                                                                 | First-layer dominance invariant (snapshots are immune)                                                             |
| **3. Span-keyed failure**                                       | **No**                     | SSA does not touch it at all. See “Additional Span-Keyed Mechanisms”                                                                                                                                                                                                                                                                                                                                                             | `test_release_plan_spans_consumed` from 07                                                                         |
| **4. Implicit ordering dependency**                             | **No**                     | See “`synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                                        | Guaranteed by code structure and review; the original gate script was canceled by the user’s 2026-11-24 Decision D |
| `compile_pattern` at 298 lines                                  | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                                    | —                                                                                                                  |
| `eval_const_expr` at 191 lines                                  | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                                    | —                                                                                                                  |
| 75 `Instruction` variants                                       | No (+1, landed)            | `Phi` was introduced in 7b.1a; under scheme A it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                                             | —                                                                                                                  |

### Register Allocator: Custom Implementation or Existing Crate?

**Verified facts (decisive)**:

1. `Operand::Register(u8)` has **0 construction sites repository-wide**—the variant is no longer
   present in the `Operand` enum in `ir.rs` (removed in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper limit of 255 (E3014 beyond
   that); from 7b.4 onward, `Operand::Value` is resolved by the allocator’s `value_slots` output to
   a frame slot (`>255` reports E3014, and no mapping reports E3017 with the instruction span).
3. `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50 `translate_*`
   functions, with function bodies distributed across `101-1558`) outputs
   `BytecodeInstruction::new(opcode, operands)`, with opcodes from `src/backends/common/opcode.rs`
   (83 constants).
4. `src/backends/interpreter/executor/ops/` is the interpreter’s opcode-dispatch family.

**Conclusion**: the so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Assessment of three approaches**:

| Approach                                           | Assessment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| -------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `regalloc` / `regalloc2` (from the rustc lineage)  | **Not adopted.** Both take rustc’s `Function` trait + MIR `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would need to implement the complete trait set (CFG, liveness, spill slots, scratch), requiring **500+ lines of adapter code for zero benefit**—because there is no real register file to color. rustc itself only performs linear scanning at this point (when `enable-llvm` is disabled)                                                                                                           |
| `graph-alloc` family                               | **Not adopted.** Same reason, and the API is less stable                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| **Custom linear scan (simplified Chaitin-Briggs)** | **Adopted (landed in 7b.4).** What YaoXiang actually needs is to map each `ValueId` to a non-conflicting `u8` stack slot according to its live interval (`OperandResolver` already has the `u8` contract and E3014 limit). Implement `src/middle/lower/regalloc.rs`: block-level `successors` backward dataflow, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`; an out-of-range result returns `Budget`, and `finalize_code_body` reports E3014 with the declaration span |

**Landing measurement (7b.4)**: the two corpus entries that previously exceeded the limit (354 / 323
monotonic slots) now use **15 / 24 frame slots** (344 / 304 values), while the other 403 corpus
entries remain behaviorally equivalent. From this point onward, E3014 means only “frame slots after
allocation exceed 255.” Block-level layout and liveness facts have been extracted into
`src/middle/lower/liveness.rs` (shared by value-slot allocation and value-release facts), with
back-edge forms exposed through the `wrapped` set. The `Phi` production batch must still first
retest `defining_block` (a prerequisite alongside the back-edge form). **Overflow handling**:
`u8`/255 remains an error handled by the budget gate—this article does not solve “a function has too
few registers”; that is a downstream consequence of `compile_pattern` recursion depth.

The dev-dependencies at `Cargo.toml:37-39` are only `criterion` / `proptest`; `[dependencies]`
contains no regalloc / petgraph / graphlib. Introducing any crate would add a new dependency
surface.

### Value-Release Facts (#591)

**Fact definition**: `Instruction::Drop { src: Operand::Value(v) }` means “the IR will no longer
read this value from this point onward,” not “the object is destroyed at this instant.” AOT consumes
it according to its own ownership model (RC records one fewer holder; the scalar path remains a
NOP); the interpreter’s `DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so
this fact has zero impact on the VM corpus.

**Release-point criteria** (`plan_value_releases` in `src/middle/lower/release.rs`, issued **before
slot allocation**):

- After the value’s last use within the block;
- And the value **does not live beyond the block** (`v ∉ live_out[b]`)—a `Phi`’s `incoming` is
  recorded in the predecessor’s `live_out`, so it is not mistaken for a use inside the merge block;
- A `Ret` value escapes with the return value, and no instruction can be inserted after the
  terminator; if the anchor is the terminator, no release is emitted;
- Back edges/use-before-def (`Liveness::wrapped`) emit no whole-value release—a linear “last use” is
  not the last use on every path, and early release is a class-D silent wrong value.

**Explicit conservative boundaries for not emitting a release**: values with no users (dead
definitions); values used only as a `Phi` incoming (use at the predecessor exit, no use point in the
successor block, so a safe landing point would require edge splitting); `wrapped`.

**Insertion order**: `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (inserts
`Drop`, recompiles the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using old-to-new flattened
indices, and rebuilds blocks through `partition_blocks`) → `allocate_value_slots`. Insertion
precedes allocation because `Drop` is an ordinary use (`use_operands` includes `src`), and the live
intervals and backend must see the same facts. After insertion, jump targets must be recompiled
because the target is the function-wide flattened **absolute index** (the coordinate contract of
`partition_blocks`).

**Landing measurement (stage two of #591)**: across 232 snapshots, `Drop vN` increased from 1,802 to
2,737 (of which 899 occur in 67 multi-block functions); `locals_total` did not change (no increase
in frame slots); the corpus differential is empty across 412/412 entries.

### Decomposition of `generate_call_expr_ir` (Landed in 7d.1)

Before decomposition, this was a single 920-line function (recorded as 746 lines at the audit point;
920 lines after moving to `middle/lower/expr/call.rs`) responsible for six call forms. The landed
form is:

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

**Two corrections to two premises in the old sketch**: ① The original design assumed that “SSA has
reduced `arg_regs` to one `ValueId` per argument, and the six branches only push without
reordering”—this premise does not hold in the current tree. C1 requires order preservation, so the
landed implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`), all moved into `CallArgs` rather than scattered across branches. ② The original
names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` / `emit_method_call` do not match
the six landed names; the table above is authoritative.

**Inline copies converged during the split** (eliminated rather than moved verbatim):
positional-argument evaluation 5→1, named-argument slot insertion 2→1, reconstruction in slot order
2→1, and positional/named index conversion 4→1.

**7d.2 assertion of “fill with 0”**: the three isomorphic `unwrap_or_else` branches that inserted
`Load 0` were changed to return the existing **E3005** (`ErrorCodeDefinition::ir_internal_error`),
carried by `CallArgs::require_complete_slots` (not the sketch’s `fill_missing`). The **only retained
zero fill** is the field zero value for the empty `Pair(Int)()` construction—this is legal zero
initialization under SPEC §4.3, and the `generic_constructor.yx` corpus asserts `z.first == 0`.

**Criteria**: the pure-movement portion requires C1 snapshot zero-diff + byte-for-byte equality
across 412 corpus entries; the assertion portion requires C4 (four new direct-drive test cases, red
under the old implementation and green under the new one).

### `synth.rs` Boundary: Turning an Implicit Callback into an Explicit Synthesized-AST Boundary

**Landed form**: `src/middle/lower/synth.rs` is the only module in L3/L4 production code permitted
to construct `ast::Expr` / `ast::Stmt` / `ast::Type`. Pattern matching, read-only queries, and test
fixtures are not synthesis. The current production synthesis points are spawn’s Lambda/Stmt and
spawn-for’s Lambda, all of which pass through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field and is not
pretended to be consumed by AST helpers. It contains runtime environment operands and named-capture
names, which the caller explicitly passes to `generate_expr_ir_with_env` together with the
synthesized node:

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

- spawn and spawn-for construct `SynthEnv` and explicitly pass it into lowering together with the
  synthesized Lambda; they no longer pre-write `pending_env_vars` / `pending_env_names`. The total
  number of environment slots is derived from `env_vars.len()`, and named upvalues are offset from
  the length of the anonymous prefix. Consequently, spawn-for’s anonymous iteration value, outer
  captures, and formal parameters each occupy their proper positions.
- Ordinary lambdas complete the environment from the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawns all traverse the same collector; generator
  variables and nested formal parameters are excluded according to lexical scope.
- Closure bodies register `SynthEnv` as `BindingLocation::Upvalue` in the existing symbol table.
  Variable reads and namespace-shadowing queries share this lexical binding and no longer read
  `closure_captures`.
- Nested closures first read the outer upvalue through `capture_operand`, then pass the value to the
  inner environment; an outer local slot with the same name is never mistaken for a captured value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates back to that depth on
  exit, including early return through `?`; capture bindings do not leak into subsequent unrelated
  lowering.
- Sema’s expression-body function checking parameterizes the existing input with
  `body_stmts + expression_body + span`, calls `check_expr` directly, and reuses tail checking
  without synthesizing a Block/Stmt/Expr; there is no reverse sema→middle/lower dependency or
  additional architecture exception.
- SpawnFromList shares the `env + [anonymous item]` argument layout in Embedded and Standard and
  injects upvalues from the same environment. The anonymous iteration value is fixed at env[0],
  named captures are read after the anonymous prefix, and formal parameters begin after the entire
  environment.
- Dual-runtime behavior tests explicitly call main() and separately assert, inside spawn-for tasks,
  both the no-capture item value and the item-plus-outer-capture value. The no-capture form also
  covers the regression restoration introduced by 74febd1f. IR assertions and actual execution are
  recorded separately; zero drift across the 403 existing corpus entries is not presented as
  behavioral coverage of this form.

**Criteria**: the D22 AST-synthesis boundary is guaranteed by code structure—L3/L4 production code
constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in `src/middle/lower/synth.rs`; pattern
matching, read-only queries, and test fixtures are not synthesis; synthesis sites outside `synth.rs`
are rejected through review. The original `scripts/ci/check-synth-boundary.py` and the CI
`synth-boundary` job were deleted under the user’s 2026-11-24 Decision D and are no longer
maintained as an automated scanning gate: heuristic token scanning cannot cover arbitrary legal use
/ alias / re-export forms (it was bypassed by `pub type` re-exports even after previous fixes), and
its maintenance cost exceeds its benefit.

D1/D2: `SynthEnv` and `BindingLocation` are both new internal types introduced in this batch, not
reuse of existing types. The former centralizes production-side environment operands, named entries,
and slot derivation into one explicit parameter. The latter promotes the former
`SymbolEntry.local_idx` to a distinguishable Local/Upvalue location. The alternatives were to
continue passing three shared fields (which cannot prevent nested overwrites and erroneous residue)
or to pass only `Vec<Operand>` (which cannot represent the correspondence between the anonymous
prefix and named captures); both were rejected for correctness reasons. The new concepts are not
synonymous with existing AST or consumption-ledger concepts and require neither import aliases nor
conversion tables.

### Disposition of the Span-Keyed Problem (the Part SSA Does Not Solve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism one: consumption-coverage assertion (mandatory, lowest cost; superseded by a stronger
form on 2026-10-13).** 07 defines `test_release_plan_spans_consumed` (now settled by `PlanId`). The
original supplement in this article proposed making it a **runtime counter** rather than merely a
test. The landed form is stronger—a **consumption ledger (`ConsumptionLedger<K>`) + a single
settlement point (E-level `W1090`)**—without introducing a new diagnostic code or relying on an
internal ir_gen counter to prove itself:

```rust
// Record how many plans typecheck handed over
self.release_plan_total = type_result.release_plan.drops.len();
// On each hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: E3xxx NLL release plan not consumed by IR */);
//   }
```

**Why this works**: a `drop()` instruction for a non-`ref` local is observable at runtime
(destructor side effects), but under YaoXiang’s current value semantics + Arc/Rc model, **“a value
that should have been dropped was not dropped” may not crash immediately**—which is exactly why the
failure was silent. Counting turns “silent” into “detectable.”

**Mechanism two: change Span keys to `DefId` or explicit plan IDs (**landed on 2026-10-13**: RFC-039
D20 / WBS 4.5 implemented this mechanism as `PlanId(u32)` structural-identity keys + mandatory
consumption settlement; see [02](02-stage-contract.md) §2 “Landing Form of Cross-Layer Contract
Keys”).** The fundamental fix is to **stop using Span as a key**. `Span` is a source location and
may drift because of macro expansion, `include`, or multi-file merging. `FunctionIR` already has a
`def: Option<DefId>` field (`ir.rs:677`), showing that DefId is available at the IR layer. **Design
judgment**: introduce `PlanId(u32)` for `ReleasePlan` and `overload_resolutions`, assigned by
ownership / overload resolution when the plans are produced and matched by `PlanId` when the IR
consumes them. **This belongs to the obligation ledger (`Obligations`) in 02 and should be
implemented together with [02](02-stage-contract.md), not in this article.**

**Mechanism three: definition-order dependency in `method_def_ordinals` (independent small item,
**landed on 2026-11-25**).** The field was originally a `HashMap<String, usize>`, with keys in the
unqualified `"{type_name}.{method_name}"` form, assigning mixed names with `#N` according to
definition traversal order. If type-check registration order differed from lowering definition
order, the same method name could resolve to a different target. **Landed form**: type checking
produces `method_def_ir_names: HashMap<PlanId, String>` **once**, at the same point where overload
candidates are registered (using either bare names or `#N` mixed names), and passes it to IR
generation through `TypeCheckResult`. The key is the `PlanId` of the **method declaration
statement** (AST structural identity, the same model as D20)—`DefId` is not assigned until
lowering’s final `assign_defs`, so it does not exist on the type-check side. Lowering reads the name
solely by declaration identity, and **a miss fails loudly with E3005** (it does not fall back to the
bare name, because such a fallback disguises “the definition name and call name do not share a
source” as a runnable program). The mutable counter and its write site were deleted, and definition
names no longer have a second derivation entry point.

### Tracking Hardcoded Discards

The original `impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`) had
three hardcoded discards. After the 7e review, there were **two real losses + one false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                            |
| -------------------------- | -------------------- | ---------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Real loss**: the closure upvalue slot count becomes zero after a `.42` round trip; persisted with v5 in 7e.1                                                                                                                                                                                                               |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive**: the field has no producer or consumer, and the language has no throw/try/catch (RFC-030 records `Throw` as a bytecode-layer reservation, while RFC-036 rejects the in-process catch boundary) ⇒ there is no “lost data”; it is a dead field and is not persisted. **It was removed (6753bbe, P10 S6.1)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Real loss**: the global table (names + types) becomes zero after a round trip; persisted with v5 in 7e.3, using the same carrier and function signature as `MonoType` (7e.4)                                                                                                                                               |

**Criterion (Decision D52)**: an empty table with no producer is not lost data; it is a dead
path—the same criterion as D32. Only a table with a producer that is not persisted constitutes data
loss. Therefore, `2312` / `2341` were included in P7 batch e (7e), while `2315` was not persisted
and, as a dead field, **was removed with P10 S6.1 (6753bbe)** (`THROW` remains a separate pending
decision). One version bump covers both real losses (`VERSION` 4→5, D17). `.42` is a build artifact,
and cross-version compatibility is not a goal.

**A third format distortion in the same 7e batch**: the `.42` type-number table was irreversible and
suffered number collisions—`Int(64)` and `Float(32)` were both `9`, while `Float(64)` was read back
as `TypeRef("_")`. The number table was changed to be reversible and collision-free (7e.4), and the
writer now rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Cascading Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                                     |
| ------------------------------------------------------------------------- | --------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| Add `ValueId(u32)` type                                                   | File header (`ValueId` definition)            | New (**landed in 7b.1a**)                                                                                  |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**landed in 7b.1a**)                                                       |
| Add `Phi` variant to `Instruction`                                        | End of the `Instruction` enum (`Phi` variant) | **+1 variant** (**landed in 7b.1a**; the enum now has 75 variants)                                         |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | +1 field (**landed in 7b.1b**)                                                                             |
| Add `ValueInfo` structure                                                 | `ValueInfo`                                   | New (**landed in 7b.1b**)                                                                                  |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**landed in 7b.1b**, with the same shape as existing accessors) |

The `pub use ...ast::Type` at the file header **is not changed by this article**—it belongs to the
scope of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **converged** single
type.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                                         | Location                              | Nature                                                                                                  |
| ---------------------------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use the “expanded into Move instructions at runtime” strategy | `127-554` (currently **66** variants) | +1 or +0 variants (see below)                                                                           |
| Add a `Phi` arm to `opcode()`                                                                  | `558`                                 | Required (`BytecodeInstr` uses an exhaustive match)                                                     |
| Add a `Phi` arm to `size()`                                                                    | `649`                                 | Required                                                                                                |
| Add a `Phi` arm to the `From<BytecodeFile>` decoding match                                     | `943-2350`                            | Required                                                                                                |
| Correct `upvalue_count: 0`                                                                     | `2312`                                | Fixed incidentally by this article (in-memory format; persistence requires a `VERSION` bump; see below) |

**The bytecode form of `Phi` requires a design decision.** There are two options (**design judgment:
A is recommended**, for the reasons under “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded in `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the beginning of the block,
  selecting by predecessor block index. **No new opcode is added**, and the `.42` format does not
  change. The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode + predecessor-index encoding, with the interpreter maintaining register
  versions on jumps. **This requires changing the `executor/` state model + the `.42` format + the
  version number.** The only benefit is size.

The decisive reason for choosing A is that a `.42` format change triggers version-number issues and
a full compatibility discussion, **whereas A’s size cost is irrelevant in interpreted-execution
scenarios** (what executes is Move, not Phi).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*` functions, distributed across `101-1558`)

| Change                                                          | Location                                                                                                                         | Nature                                                                                       |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                                    | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add an arm                                                                                   |
| Add an `Instruction::Phi` translation arm                       | Inside the dispatch match, before `Free` (533)                                                                                   | New branch that expands into a Move sequence (scheme A)                                      |
| Keep the locations of the existing 9 NOP degradations unchanged | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as 9 instructions**: `655-657` covers 2 variants, and `658-660` covers 4 variants |

**SSA-ization does not reduce the number of NOPs.** These nine degradations reflect gaps between IR
expressiveness and bytecode expressiveness; SSA-ization does not touch them.

#### `src/backends/interpreter/executor/`

Under scheme A, `executor/` requires **no changes**—`Phi` disappears during the `translator.rs`
phase, before it can be observed by the interpreter. **This is the second decisive reason for
choosing A.**

`BytecodeInstr::Switch` has an active implementation at `executor/ops/control.rs:90`, but `ir.rs`
contains **no** `Switch` / `BrTable` / `JumpTable` variant (verified: all three names have zero hits
in `ir.rs`)—this is a **reverse gap**: the bytecode layer has instructions that the IR layer cannot
produce. It does not affect this article, but it is recorded here because it shows that “IR →
bytecode” is not surjective.

The dispatch match in `executor/debug.rs:194` likewise requires no changes (under scheme A there is
no new opcode).

### Compiler Change List

**File by file, function by function.** All line numbers are the **starting point** of the change
(verified):

| No. | File                                                                  | Location                                                                       | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `src/middle/ir/ir.rs`                                                 | `Operand` enum definition                                                      | Add/remove `Operand` variants (**7b.1a landed**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 2   | `src/middle/ir/ir.rs`                                                 | End of the `Instruction` enum (`Phi` variant)                                  | Add `Instruction::Phi` (**landed in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 3   | `src/middle/ir/ir.rs`                                                 | `FunctionBody::Code`                                                           | Add `values` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 4   | `src/middle/ir/ir.rs`                                                 | `ValueInfo`                                                                    | Add `ValueInfo` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 5   | `src/middle/ir/ir.rs`                                                 | `values()` / `values_mut()` accessors                                          | Add accessors (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 6   | `src/middle/ir/ir.rs`                                                 | `pub use ast::Type`                                                            | **Do not change `pub use ast::Type`** ([03](03-type-unification.md) scope; recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 7   | `src/middle/core/ir_gen.rs`                                           | `884-891` `next_temp_reg`                                                      | Return `Operand::Value`, increasing monotonically without rollback (**landed in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; add an independent `next_value` counter starting at 0 per function body, and the three statement-level recycling points only roll back `next_temp`, not it)                                                                                                                                                                                                                   |
| 8   | `src/middle/core/ir_gen.rs`                                           | `1954-1959`                                                                    | **Delete** statement-level recycling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 9   | `src/middle/core/ir_gen.rs`                                           | `3632-3638`                                                                    | **Delete** statement-level recycling, including the `result_reg.is_none()` guard                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| 10  | `src/middle/core/ir_gen.rs`                                           | `4737-4742`                                                                    | **Delete** statement-level recycling                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 11  | `src/middle/core/ir_gen.rs`                                           | `1745-1759` / `1819-1822`                                                      | Replace with an RAII guard (`generate_method_ir`, entry `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 12  | `src/middle/core/ir_gen.rs`                                           | `1858-1866` / `2026-2029`                                                      | Replace with an RAII guard (`generate_function_ir`, entry `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 13  | `src/middle/core/ir_gen.rs`                                           | `2116` / `2180`                                                                | Replace with an RAII guard (`generate_curry_innermost_func`, entry `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 14  | `src/middle/core/ir_gen.rs`                                           | `2224-2229` / `2284-2288`                                                      | Replace with an RAII guard (`generate_curry_function_ir`, entry `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 15  | `src/middle/core/ir_gen.rs`                                           | `2768-2777` / `2820-2851`                                                      | Replace with an RAII guard (`generate_anon_binding_ir`, entry `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 16  | `src/middle/core/ir_gen.rs`                                           | `4686-4695` / `4767-4774`                                                      | Replace with an RAII guard (`generate_lambda_body_ir`, entry `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 17  | `src/middle/core/ir_gen.rs`                                           | `1987-2000`                                                                    | Extract the E3014 check into `check_register_budget()`, shared after unifying the conventions at `1798`/`2001`                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 18  | `src/middle/core/ir_gen.rs`                                           | `1798`                                                                         | Change `take_cur_locals(param_types.len())` to `take_cur_locals(self.temp_high_water)`, eliminating the inconsistent convention                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 19  | `src/middle/core/ir_gen.rs`                                           | `248-249`                                                                      | Delete the comment contract (now enforced by the type system), replacing it with a pointer to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 20  | `src/middle/lower/loops.rs`                                           | `generate_spawn_for_ir`                                                        | Change the call to `synth::synth_closure` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 21  | `src/middle/lower/expr/spawn.rs`                                      | `generate_spawn_expr_ir`                                                       | Change the call to `synth::synth_closure` and remove the write/clear logic for shared pending fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 22  | `src/middle/lower/expr/closure.rs`                                    | `generate_lambda_expr_ir`                                                      | Read `SynthEnv` from the arguments instead of `mem::take`ing shared fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 23  | `src/middle/lower/{mod,scope}.rs`                                     | Symbol table and `NestedBodyGuard`                                             | Remove the `closure_captures` field; replace it with `BindingLocation::Upvalue` lexical binding and depth-based restoration (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                         |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`              | Variable and namespace queries                                                 | Change `closure_captures.contains_key` to query the lexical upvalue; unify capture materialization through `capture_operand` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                        |
| 25  | `src/middle/core/ir_gen.rs` (audit-point path)                        | `341` + `1942`                                                                 | ~~Add span-keyed consumption counting~~ → covered by 4.5’s `PlanId` consumption ledger (read and accounting in the same operation, settlement W1090); 7c.2 verified zero triggers, with no code change                                                                                                                                                                                                                                                                                                                                                   |
| 26  | `src/middle/lower/{mod,stmt}.rs`, sema-side `sema/{checker,types}.rs` | `generate_method_ir` definition name + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**landed in 7c.3**: type checking produces mixed names by declaration `PlanId`; lowering only reads them)                                                                                                                                                                                                                                                                                                                                                                                                          |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                      | Audit-point `ir_gen.rs:7269-8014`                                              | Split into `CallArgs` + 6 `emit_*` functions (**landed in 7d.1**: `eb13cac`; the main function `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 28  | `src/middle/lower/expr/call.rs`                                       | Audit-point `ir_gen.rs:7838-7846`                                              | Change the “fill with 0” fallback to return the existing E3005 (**landed in 7d.2**: `e246d6d`; legal empty-construction zero values are retained)                                                                                                                                                                                                                                                                                                                                                                                                        |
| 29  | `src/middle/lower/synth.rs`                                           | **New**                                                                        | Synthesized-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 30  | `src/middle/ir/verify.rs`                                             | **New** ([07](07-equivalence-oracle.md) first layer)                           | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 31  | `src/middle/passes/codegen/translator.rs`                             | Dispatch match                                                                 | Translation of `Instruction::Phi` (**landed in 7b.3**: under scheme A, expansion occurs at **block entry**—`plan_phi_edges` / `emit_phi_prologue` emit `Move` groups per predecessor, existing `JMP`s skip between groups, and incoming-edge jumps are redirected to the group start according to `(predecessor, merge-block first instruction)`; the `Phi` arm of `translate_instruction` is reduced to an unreachable E8001 defensive arm—a single return position cannot hold multiple Moves distributed by predecessor, so reaching it fails loudly) |
| 32  | `src/middle/passes/codegen/operand.rs`                                | `36-45` / `72-77`                                                              | Add an `Operand::Value` resolution arm; remove the `Temp` arm (`39-45`) (**landed in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; no mapping reports E3017 with the instruction span); removal of the `Temp` arm landed first in 7b.1a)                                                                                                                                                                                                                                                         |
| 33  | `src/middle/core/bytecode.rs`                                         | `127-554`                                                                      | **Unchanged under scheme A** (`Phi` does not enter bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 34  | `src/middle/core/bytecode.rs`                                         | `558` / `649` / `943-2350`                                                     | **Unchanged under scheme A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 35  | `src/middle/core/bytecode.rs`                                         | `2312`                                                                         | Correct `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 36  | `src/backends/interpreter/executor/**`                                | —                                                                              | **No changes under scheme A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 37  | `src/middle/lower/regalloc.rs`                                        | **New**                                                                        | Linear-scan allocator (**landed in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` handles only intervals and slots, with liveness facts sourced from `liveness.rs`; returns `value_slots` and `frame_slots = named_base + max_live`; an out-of-range result returns `Budget`, and `finalize_code_body` reports E3014)                                                                                                                                                                                                         |
| 38  | `scripts/ci/check-synth-boundary.py`                                  | **Canceled**                                                                   | The boundary sentinel script was canceled under the user’s 2026-11-24 Decision D; no replacement is created                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| 39  | `src/middle/lower/liveness.rs`                                        | **New**                                                                        | Sole implementation of block-level layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                                         |
| 40  | `src/middle/lower/release.rs`                                         | **New**                                                                        | Value-release facts (#591): CFG liveness criteria, insertion, and jump-target recompilation; stage one covers the straight-line subset, and stage two extends to the CFG                                                                                                                                                                                                                                                                                                                                                                                 |

### Backward Compatibility: Version Number for the `.42` Format

**Verified facts**: the `.42` persistence format **already has a version-number
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` (`"YXBC"`)
and `VERSION: u32 = 4`, writes them to the header (`:342-343`), and validates them while reading
(`:454-467`; a mismatch reports “unsupported bytecode version”).

**Design judgment (a direct consequence of scheme A)**:

- `Phi` is expanded into a Move sequence in the `translator.rs` phase and **does not produce a new
  opcode**.
- The 83 constants in `opcode.rs` have **zero changes**, `opcode_name()` (`120`) is unchanged, and
  the decoding match (`bytecode.rs:943-2350`) is unchanged.
- The `.42` field layout has **zero changes**, and `VERSION` remains 4. Old `.42` files can still be
  read by the new binary, and new `.42` files can still be read by the old binary. **SSA-ization
  itself does not require a version bump.**

**The only scenario requiring a version bump is correcting `2312 upvalue_count`** (Decision D17: fix
it and handle it together with the version bump): add an `upvalue_count` field to `BytecodeFunction`
and have the encoder write it. This is a **new field in the format**, so `VERSION` is raised from 4
to 5. The existing version check on the reader rejects old files according to existing
behavior—`.42` is a build artifact (`main.rs:671`), cross-version read compatibility is not a goal,
and no additional migration mechanism is needed for the version bump. The allocated but unused
opcode values (D32/D34’s `Switch` / `TailCall`) are reclaimed together with the version bump.

## Implementation Points

### Batch Strategy

Divide the work into four batches. **Each item within a batch receives an independent commit,
independent criteria, and independent revert.** In the table below, “change item” refers to the
corresponding number in “Compiler Change List” above.

| Batch       | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Change items                 | Criteria                                                                                                                                                             | Rollback point                                                                                                                                        |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Batch a** | Eliminate multiple definitions: delete the three statement-level recycling points → replace six save/restore pairs with an RAII guard → unify conventions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | 8-10 (first) → 11-16 → 17-18 | Deleting recycling: **C4** (behavioral equivalence + first-layer dominance invariant). RAII and convention unification are pure movements: **C1** snapshot zero-diff | One commit per item; `git revert` rolls it back                                                                                                       |
| **Batch b** | Switch to the SSA form: `ir.rs` structural changes + change temporary values to produce `Operand::Value` (mechanical replacement) → add the `Phi` arm to `translator.rs` (scheme A) → linear-scan allocator. Within the batch, the WBS third-level tasks run serially: 7b.1a (`Operand` variant convergence + introduction of `Instruction::Phi`, **landed**) → 7b.1b (`FunctionIR` / `BasicBlock` / type-annotation fields, **landed**) → 7b.2 (`next_temp_reg` produces `Operand::Value`, **landed**) → 7b.3 (`Phi` arm in `translator.rs` + population of `BasicBlock.successors`, **landed**) → 7b.4 (linear-scan allocator + deletion of the three statement-level recycling points, in the same batch as 7a.1, **landed**) | 1-5, 7 → 31-32 → 37          | **C4**: behavioral equivalence + all-green `verify_ssa` + `.42` round-trip tests                                                                                     | The `ir.rs` changes **occupy one commit by themselves** (the type changes affect compilation repository-wide and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code change) → make `method_def_ordinals` read-only (the sentinel script was canceled under the user’s 2026-11-24 Decision D)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | 20-24, 29 → 25 → 26          | **C4**: behavioral equivalence; consumption counting produces zero triggers on the new diagnostic (otherwise, a real mismatch exists)                                | Independent commit                                                                                                                                    |
| **Batch d** | Decompose `generate_call_expr_ir` + turn the “fill with 0” fallback into an assertion (**landed**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | 27-28                        | Pure-movement portion: **C1** snapshot zero-diff. Assertion portion: **C4** corpus differential + first-layer verifier                                               | Independent commit                                                                                                                                    |

**The three dependencies whose order within the batches cannot be exchanged**:

1. Batch a’s “delete recycling” comes after batch b’s `ir.rs` changes (deleting the three
   statement-level recycling points landed in 7b.4 together with the linear-scan allocator, with
   7a.1 executed alongside them)—first allow `next_temp` to increase monotonically, so that
   `ValueId` has the semantic foundation of “single definition” (this semantics becomes effective
   after 7b.2’s `next_temp_reg` change to produce `Value` and 7b.3’s `Phi` arm land).
2. Batch b’s `Phi` arm must precede batch d’s decomposition—otherwise, the decomposition would move
   the old `arg_regs` ordering assumptions unchanged into the new file.
3. Batch d must come last—it depends on the first two batches having converged the `arg_regs`
   semantics to “one independent `ValueId` per argument.”

**Position relative to RFC-039**: all four batches fall within **P7** of RFC-039, with criteria
tiers (`verify_loose` / `verify_ssa`) established by P2. The batches are **serial**, but items 8-10
/ 11-16 / 17-18 within batch a have only ordering constraints and no coupling.

### Hard Prerequisites

**Prerequisite one: criteria baseline.** The first-layer verifier’s `verify_loose` mode from
[07](07-equivalence-oracle.md) **must first pass on the existing non-SSA IR** before batch a may
begin.

The reason is that SSA-ization uses C4 as its criterion (behavioral equivalence + invariants). If
the invariant verifier itself cannot pass on the existing IR before the refactoring, every
acceptance step in batches a–d lacks an executable criterion and can rely only on corpus
differentials—yet corpus differentials are **exactly insensitive** to defect classes 1/2/3 (as
demonstrated by “Alternative A” in 07). **This is a genuine ordering constraint.**

**Prerequisite two: convergence of type representations.** [03](03-type-unification.md) must
complete the convergence of `pub use ast::Type` at `ir.rs:3` and remove the
`From<MonoType> for IrType` bridge at `bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` would
introduce a third set of type-compatibility checks.**

### Rollback Strategy

- Each change receives an independent commit; the `git revert` granularity equals the change-item
  granularity.
- The `ir.rs` structural changes in batch b are the **only changes that cannot be rolled back
  incrementally** (type changes affect compilation repository-wide). Therefore, they must **occupy
  one commit by themselves**, and batch a must already have passed with a revertible baseline before
  that commit.
- **Do not use a feature flag.** The reason is that adding/removing `Operand` variants cannot be
  isolated by a runtime switch; a feature flag would cause CI to stop testing the other path over
  the long term—a recurrence of the “test wiring relies on human memory, and corruption occurs
  silently” problem recorded in RFC-039.

### Expectation Management: Net Increase of 900–1,600 Lines

**This must be stated up front, or the work will be challenged midway through implementation with
“the line count did not go down.”**

| Item                                          | Line-count change                                                                                                                                                                        |
| --------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Starting point                                | `ir_gen.rs` **8,448**                                                                                                                                                                    |
| Delete three statement-level recycling points | **−15**                                                                                                                                                                                  |
| Replace six save/restore pairs with RAII      | Net ±0 (the RAII guard definition adds about 20 lines, while the use sites fall from 22 lines to about 12)                                                                               |
| Modify `next_temp_reg`                        | +5                                                                                                                                                                                       |
| Decompose `generate_call_expr_ir`             | **+40–80** (the signatures and parameter-passing overhead of 6 `emit_*` functions; this is the typical cost of a pure-movement decomposition—**decomposition increases the line count**) |
| Span-keyed consumption counting               | +15                                                                                                                                                                                      |
| Make `method_def_ordinals` read-only          | +20                                                                                                                                                                                      |
| New `synth.rs` file                           | +80–120                                                                                                                                                                                  |
| New `verify.rs` file                          | +400–600 (the first layer of 07, although within this article’s scope, it is counted independently)                                                                                      |
| New `regalloc.rs` file                        | **+500–1,000** (measured: 271 lines in 7b.4)                                                                                                                                             |
| **Total**                                     | **`ir_gen.rs` grows from 8,448 to about 8,600–8,800; including new files, the net increase is 900–1,600 lines**                                                                          |

**The early expectation of “8,448 → 5,000–6,000” was wrong**, and the measured extrapolation
produced the opposite result. The reason must be explained:

1. **The core benefit of this article is not fewer lines; it is eliminating an entire class of
   defects that “fail without an error.”** Six manual save/restore pairs (22 lines) become about 12
   lines plus a guard type after SSA + RAII—**the line count is almost unchanged, but “forgot to
   restore” changes from a possibility into a compile error**.
2. **Pure-movement decomposition necessarily increases the line count.** Decomposing the 746-line
   `generate_call_expr_ir` into 7 functions requires repeating the signature (the function already
   has `#[allow(clippy::too_many_arguments)]`, `7268`), `&mut self` binding, and error propagation
   for each function. **“Splitting the file to reduce line count” is a misconception—it reduces
   cognitive load, not physical lines.**
3. **The new verifier and allocator increase the line count.** These two additions—approximately
   900–1,600 lines—are precisely the **carriers of the benefit**.

**An honest statement of the net benefit**:

> In terms of lines, this article will most likely produce a **net increase**. The benefit lies in
> **verifiability**—turning defects that “fail without an error” into invariants that cause the
> build to fail. If line count is used as the acceptance criterion, this article will fail; the
> correct acceptance criterion is the one in the “Batch Strategy” section.

**This stage intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see Prohibition Two in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is necessary**. The legitimacy of the increase is
established by the separation-of-responsibilities argument: SSA-ization removes “register
allocation + definition discipline” from lowering and moves it into independent modules, trading
increased code volume for the elimination of the two classes of manual discipline that produce
“misalignment without an error, only an incorrect value”: six manual save/restore pairs and the
semantic reordering of `arg_regs`.

## Key Decisions and Rationale

### Three Core Decisions

**Decision one: temporary-value strategy—delete the three statement-level rollbacks so that single
definition becomes a mathematical consequence of construction.** The current rollbacks (`1954-1959`
/ `3632-3638` / `4737-4742`) exist to reuse temporary slots. Deleting them allows `next_temp` to
increase monotonically, and every temporary slot naturally has one definition site. Hand-copied
differences such as **“the criterion is consistent, but the guard differs”** (`3632` has a
`result_reg.is_none()` guard, while the other two do not) disappear as a result. The cost is
increased slot occupancy—`temp_high_water` already has an upper-limit check at 255 (`1992-2000`) as
a backstop.

**Decision two: do not perform mem2reg; perform explicit renaming only.** The reasons are given
under “Value Identification”: YaoXiang’s `&` / reference / ownership semantics make “which slots can
be promoted to memory” a type-system problem that requires the type representation converged in
[03](03-type-unification.md). **Performing mem2reg before 03 is guessing.** Explicit renaming only
requires changing the return-value semantics of one `next_temp_reg` and deleting three rollbacks; it
does not touch the control flow of any lowering algorithm.

**Decision three: use scheme A for `Phi` (an IR-only pseudo-instruction expanded into a Move
sequence).** `executor/` and the `.42` format have **zero changes**, and the regression surface is
confined to L3. The decisive reason is that a `.42` format change triggers version-number issues and
a full compatibility discussion, while A’s size cost is irrelevant under interpretation (what
executes is Move, not Phi). The cost is that `Phi` is not visible in `dump_bytecode` (this must be
considered when entering the C1/C2 stages, where 07’s third layer compares them).

### Rejected Alternatives

**A. Perform the complete decomposition at once (SSA + decomposition + `synth` boundary + allocator
simultaneously). Rejected.** This violates 07’s core principle: criteria must be tiered by category.
Mixing four batches into one PR mixes pure-movement changes with C4 changes, and snapshot drift
cannot be attributed—if a snapshot changes, it is impossible to tell whether the decomposition moved
something incorrectly or the SSA change did so. **The rollback granularity degrades from “change
item” to “everything.”**

**B. Split the file first and optimize ordering afterward. Rejected.** Splitting does not eliminate
any root cause: the six manual save/restore pairs remain scattered across 10 files, and the semantic
reordering of `arg_regs` still requires manual reasoning. Worse, **splitting first loses the
opportunity to “build criteria before making changes”**—the decomposition produces a large
line-level diff that mixes into the later SSA diff and invalidates review. This has the same root
cause as the eight orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78 tests
that never ran): **if the order is wrong, every subsequent step accelerates on the wrong
foundation.**

**C. Introduce an intermediate SSA layer without changing the existing lowering. Rejected, but
recorded as “a third path that was once considered.”** The form is to leave `ir_gen.rs` unchanged
and add a pass that converts its non-SSA IR into SSA IR. **The advantage** is that lowering remains
untouched and rollback is easy. **Reasons for rejection**: (1) It does not eliminate the root cause
of defect class 1—the three statement-level recycling points remain in `ir_gen.rs`, and the six
save/restore pairs remain separated by 59–161 lines. A conversion pass can merge multiple
definitions into `Phi`, but **it cannot fix “an inner function’s name leaking into the outer
scope”**—that is an error in `cur_locals` save/restore that occurs before the IR form and is
invisible to the conversion pass. (2) It makes SSA a second representation—the repository already
has the precedent of three parallel type representations, and this project’s core lesson is that
**“boundaries exist only in human awareness.”** (3) `verify_loose` would become a permanent burden.

**D. Keep the current implementation and only add a verifier. Rejected as the sole solution, but it
is a component of this article.** RFC-039 Alternative B reaches the same judgment: a gate can
prevent regression, but it cannot fix the current implementation. **However, what D can do must be
stated clearly**: D can **catch instances** of defect classes 1/2/3 (provided the verifier covers
dominance, type consistency, and inner isolation), but it cannot catch defect class 4
(`closure_captures` leakage)—that requires a cross-function liveness assertion beyond the function
boundary of `verify(&ModuleIR)`. **Therefore, D is not an alternative to this article; it is a
prerequisite.**

## Known Limitations and Risks

### Risks

- **Net code increase of 900–1,600 lines** (new `verify.rs` / `regalloc.rs`). **This is not a risk
  point**—the 2026-10-03 decision canceled line-count / size gates, and the scale issue is addressed
  through separation of responsibilities (see Prohibition Two in [08](08-maintenance-mechanism.md)).
  The increase is justified by replacing the two classes of manual discipline that produce
  “misalignment without an error, only an incorrect value”: six manual save/restore pairs and the
  semantic reordering of `arg_regs`.
- **The “single definition” check in `verify.rs` is meaningless in the non-SSA form**
  (`Operand::Local` allows multiple definitions)—07 already records this limitation, and
  `verify_loose` is its degraded mode before this batch.
- **Deleting statement-level recycling changes the temporary-slot allocation pattern** (executed in
  7b.4, in the same batch as 7a.1): after recycling is deleted, slots are reused by the linear-scan
  allocator according to live intervals, and **the allocation results change**—this is precisely why
  C4 must run the full corpus for real; the measured 403/403 differential is empty.
- **`u8` / 255 slot limit**: the two corpus entries that exceeded the limit after recycling was
  deleted (`string_ops.yx` with 354 monotonic slots, `list_comp.yx` with 323 monotonic slots) are
  compressed by the allocator to **15 / 24 frame slots**; the budget gate now reports E3014 only
  when the allocation genuinely does not fit, with the function-body declaration span, rather than
  incorrectly rejecting the “cumulative number of temporary values.”
- **The advantage must also be recorded**: turning errors that “cannot be tested” into invariants
  that “can be tested”; no backend changes (`executor/` and `.42` have zero changes); no changes to
  `Instruction` semantics (all 76 → 77 variants are retained, and all 50 `translate_*` functions are
  retained); incremental delivery is possible (each item can be reverted independently).

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for the
> individual decisions. **This article leaves no pending items.**

## See Also

### Documents

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) —
  overarching framework; four-layer model, criteria tiers, P1-P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard prerequisite**; definition of the C4
  category, `verify_loose` / `verify_ssa`, three-layer criteria, and the limitation that snapshots
  are immune to `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard prerequisite**; convergence of 3
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — `Obligations` ledger; ownership of the `PlanId`
  conversion for `ReleasePlan`
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — 8 orphan test trees; the counterexample of
  “create the directory first, then fail to wire up the tests”

### Code Locations

**IR Definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` ([03](03-type-unification.md) scope)
- `src/middle/core/ir.rs:12-20` — 7 `Operand` variants
- `src/middle/core/ir.rs:47-533` — 76 `Instruction` variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (the feasibility basis for the
  `PlanId` scheme)
- `src/middle/core/ir.rs:689-719` — accessors such as `all_instructions`

**Defect Class 1 (Multiple Definitions and Save/Restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for 7 nested function-body entry
  points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — sole table-extraction + E3014 budget point
  (`MAX_REGISTERS = 255`), combining block splitting / slot allocation / table extraction
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only inside `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (sole production point for `value_slots`
  and `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level recycling was
  removed in 7b.4, with slot reuse delegated to the allocator
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — the “jump target exists” invariant
  referenced by 07

**Defect Class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  the clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill with 0” fallback

**Defect Class 3 (Span-Keyed Contracts)** — the following are **audit-point** evidence pointers
(after the 4.5 key migration: the `release_plan` / `overload_resolutions` keys have been converted
to `PlanId`; see [02](02-stage-contract.md) §2 “Landing Form of Cross-Layer Contract Keys” for
current pointers; `method_def_ordinals` was eliminated in 7c.3 under mechanism three)

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of the three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write site of
  `method_def_ordinals` (key is the unqualified `"Type.method"`; **the field was removed in 7c.3**,
  and this is audit-point evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — the two fields in the propagation structure
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — definition and
  production of `ReleasePlan`
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer propagation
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

- `src/middle/core/bytecode.rs:127-554` — 66 `BytecodeInstr` variants
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule` (1,408
  lines)
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hardcoded discards (compare `2344` /
  `2347`); old audit records, with the review conclusion in this article’s “Tracking Hardcoded
  Discards” section (two real losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (the bridge awaiting removal
  in [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — 9 NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` limit of
  255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; the file contains 83 constants
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current Test State**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]`, 0 `mod tests`
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, with 29 tests
  in total; `def_assign` / `local_slots` positively pin DefId and slot naming, with no IR structural
  invariant verification
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — four references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the final test in the file; the file contains 1,209 lines
  / 23 `#[test]` functions)

**Engineering Configuration**

- `Cargo.toml:37-39` — dev-dependencies are only `criterion` / `proptest`; `[dependencies]` contains
  no regalloc / petgraph / graphlib
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans the `/rfc/draft`
  directory; this article is not under that directory and is referenced by RFC-039 and the directory
  index

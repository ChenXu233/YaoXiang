# SSA Conversion of the Intermediate Representation

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). See
> the main text of RFC-039 for the four-layer model, acceptance-criterion tiers, and execution-stage
> order; see the [index for this directory](index.md) for the positioning of each companion
> document.

## Positioning and Scope

This document addresses L3-layer IR construction discipline and proposes a construction model with
the principle of “one definition per value” for `src/middle/core/ir_gen.rs` (8,448 lines). **The
goal is not to introduce a new instruction set, but to eliminate three classes of discipline defects
that fail silently without producing any error**:

1. Six manually implemented register save/restore sequences scattered dozens of lines apart;
2. Semantic reordering of `arg_regs` shared by six branches inside `generate_call_expr_ir`
   (`ir_gen.rs:7269-8014`, 746 lines);
3. Silent failure of cross-layer contracts keyed by `Span`.

This document is responsible for: IR shape changes (`Operand` / `Instruction`), temporary-value
allocation discipline, explicit cross-layer contracts, decomposition of call-expression dispatch,
and the wiring of the static IR verifier.

This document is not responsible for: type-representation convergence
([03](03-type-unification.md)), stage contracts and the obligation ledger
([02](02-stage-contract.md)), the definition and gating of equivalence criteria
([07](07-equivalence-oracle.md)), frontend paradigms ([05](05-frontend-paradigm.md)), or cleanup of
dead code and empty-design artifacts ([06](06-cleanup-inventory.md)). This document repeatedly cites
the conclusions of those documents without repeating their arguments.

**The criterion category** follows **C4 (IR Shape Changes)** from
[07 Equivalence Criteria](07-equivalence-oracle.md): **behavioral equivalence + IR structural
invariants**, rather than byte-for-byte equality of IR snapshots. SSA conversion necessarily changes
the IR shape; insisting on snapshot equality would encourage the team to weaken the criteria—the
exact trap recorded in 07.

**Its position in the RFC-039 stage sequence is P7** (`ir.rs` / `ir_gen.rs` / `bytecode.rs` /
`translator.rs`, with acceptance requiring behavioral equivalence and a green `verify_ssa`). The
implementation batch numbers within this document (batches a–d) are distinct from the ordering
within P7: the former are this document’s batching strategy, while the latter is RFC-039’s global
stage sequence.

## Feasibility Preconditions

**Verified facts.** The IR already possesses **all structural preconditions required for SSA
construction**:

| SSA precondition                | Current repository state                                                                                         | Location                                                               |
| ------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Explicit CFG                    | `BasicBlock { label, instructions, successors }`                                                                 | `BasicBlock` in `src/middle/ir/ir.rs`                                  |
| Explicit entry block            | `FunctionBody::Code { blocks, entry, locals }`                                                                   | `FunctionBody` in `src/middle/ir/ir.rs`                                |
| Scope nesting information       | `LocalSlot::scope_depth` (“0 = function parameter layer, used to disambiguate duplicate names in nested scopes”) | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Three-address form              | 76 variants, 54 with `dst: Operand`, and 3 with `dst: Option<Operand>`                                           | `Instruction` in `src/middle/ir/ir.rs`                                 |
| Per-instruction span            | Every variant has a `span: Span` field                                                                           | Same as above                                                          |
| Value types can be annotated    | `LocalSlot::ty: MonoType`                                                                                        | `LocalSlot` in `src/middle/ir/ir.rs`                                   |
| Upper-bound check on slot count | Table extraction and the E3014 budget gate unified at one point (`MAX_REGISTERS = 255`)                          | `finalize_code_body` in `src/middle/lower/scope.rs` (from 7b.4 onward) |

**If these preconditions were absent, the cost estimates in this document would be completely
different.**

**The two decisive points are as follows:**

**First, SSA conversion does not add a capability; it removes a dependency on one.** In the current
implementation, temporary slots are **deliberately designed to be defined multiple
times**—`generate_function_ir` and `generate_block_ir` in `src/middle/lower/stmt.rs`, and
`generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` explicitly roll `next_temp` back in
three places. The first step of SSA conversion is to **remove these three rollbacks**, making
`next_temp` increase monotonically. Once they are removed, **every temporary slot naturally has
exactly one definition point**—single definition changes from “a rule that must be checked” to “a
mathematical consequence of the construction method.” Batch a only consolidated the save/restore
surface (see “Defect Class 1”); the three rollbacks were removed with 7b.4 in batch b, when the
allocator took over slot reuse (2026-11-22).

**Second, the upper bound on slot count is a hard check, and removing the rollbacks briefly caused
the slot count to become unbounded (resolved in 7b.4).** The budget gate in
`src/middle/lower/scope.rs` reports E3014 when the count exceeds 255. After removing the three
reclamation paths, running the full corpus produced two corpora that crossed the limit and triggered
E3014: `src/std/tests/string_ops.yx` with 354 slots and
`tests/yaoxiang/01-syntax/control-flow/list_comp.yx` with 323 slots; peak slot counts in the
remaining corpora rose from 51 to 211. **After 7b.4 landed**, the linear-scan allocator reuses slots
by live intervals, and the two corpora measured frame slots of **15 / 24** (344 / 304 values); the
remaining corpora are behaviorally equivalent at 403/403. From that point onward, E3014 means only
“frame slots after allocation >255.”

**Taken together, these two points mean:** lower already maintains all bookkeeping information
required for SSA; it merely **discards** that information. 7b.4 makes the allocator responsible for
slot reuse and removes the reclamation paths. The bulk of the SSA conversion effort therefore lies
in decomposing `generate_call_expr_ir` and making cross-layer contracts explicit, rather than in
building IR expressive capability.

### Prerequisite: Unification of Type Representations

**Verified fact.** `src/middle/core/ir.rs:3`:

```rust
pub use crate::frontend::core::parser::ast::Type;
```

`ir.rs:6` also has `use crate::frontend::core::typecheck::MonoType;`, and `LocalSlot::ty`
(`ir.rs:656`) uses `MonoType`. A third representation exists on the serialization side, `ir::Type`,
bridged by `impl From<MonoType> for IrType` at `bytecode.rs:2353`.

In other words: **two type representations coexist in the IR, and one of them directly `pub use`s
the AST type.**

SSA conversion must add a `Phi` variant, record a type for every SSA value (for the verifier’s “type
consistency” invariant in 07), and determine whether the types of two predecessors at a CFG merge
point are compatible. **If type representations have not yet converged, SSA would require a separate
type-compatibility check for each representation**—and the third representation would grow
accordingly.

This is not a question of “which should be done first”; it is a question of **which ordering would
produce three separate type-compatibility implementations**.
[03 Type Representation Unification](03-type-unification.md) must first complete the convergence of
`pub use ast::Type` at `ir.rs:3` and remove the bridge at `bytecode.rs:2353`. Item 6 in this
document’s change list explicitly records that `ir.rs:3` **is not changed by this document**.

## Current State: Four Classes of Defects

`ir_gen.rs` is not “an ugly file that nevertheless works.” It is a file whose **correctness depends
on humans reviewing every line**:

- The file contains **0 `#[cfg(test)]` blocks and 0 `mod tests` modules** (measured).
- `src/middle/core/tests/mod.rs` declares three modules—`bytecode`, `def_assign`, and
  `local_slots`—with 29 tests in total. Of these, `def_assign.rs` and `local_slots.rs` provide
  **positive** coverage of ir_gen’s DefId allocation and local-slot naming (at sentinel level),
  while all four references to ir_gen in `bytecode.rs` (`421` / `423` / `1028` / `1173`) are
  **negative assertions**—“ir_gen does not produce,” “ir_gen also does not construct,” and “the
  ir_gen frontend does not construct the corresponding IR.”

In other words, ir_gen has 29 sentinel-level tests pinning local behavior, but **has no IR
structural-invariant validation**—dominance, single definition, jump targets, or type consistency.
None of the three modules declared by `middle/core/tests/mod.rs` makes positive assertions about the
overall IR shape.

This file also happens to contain several classes of defects that **compile successfully, pass all
checks, and let the program run while producing incorrect values**. Their common property is: **they
fail without producing an error**.

That is where the highest risk lies. The issue is not that “the function is too long” or that “the
naming is confusing,” but that **there is no machine-executable enforcement mechanism for this
file’s core invariants**.

The contract “save state before generating a nested function body and restore it afterward;
otherwise, names from the inner function leak into the outer function” is enforced by the type
system: `NestedBodyGuard` in `src/middle/lower/scope.rs` exclusively holds `&mut` access to the
generator, and frame removal and restoration each have exactly one implementation (see “Defect Class
1”).

**Why adding only a verifier is not enough**: a verifier can **catch** these defects, but it cannot
catch the **causes** of those defects. The cause is not that “a reviewer missed something,” but
that:

> **The current IR shape itself permits a slot to be defined multiple times, and ir_gen’s
> temporary-register allocator actively depends on this property.**

The concrete evidence is three statement-level register-reclamation paths (`generate_function_ir` /
`generate_block_ir` in `src/middle/lower/stmt.rs`, and `generate_lambda_body_ir` in
`src/middle/lower/expr/closure.rs`). At the end of each statement, they **roll `next_temp` back** to
the greater of “the last named slot” and `temp_floor`
(`self.next_temp = named_watermark.max(self.temp_floor);`). This means that the same
`Operand::Local(n)` slot is **written repeatedly within the same function body**, and the number and
order of writes, as well as live intervals, are determined entirely by the single manual decision of
**when to perform the rollback**.

Under this shape, “single definition” is not a rule that can be applied incrementally; it **directly
conflicts with the register-allocation strategy**. SSA conversion is therefore not a matter of
adding a check to the existing code; it requires **replacing the allocation strategy that depends on
multiple definitions**. The good news is that replacing this strategy is inexpensive—see
“Feasibility Preconditions” above.

### Defect Class 1: Multiple Definitions and Manual Save/Restore (the Three Reclamation Paths Removed in 7b.4)

**Verified fact.** There are seven entry points that require save/restore when entering a nested
function body. Batch a (7a.2) consolidated them into one RAII guard: `NestedBodyGuard<'a>` in
`src/middle/lower/scope.rs` (`Deref`/`DerefMut` to the generator; `Drop` restores unconditionally;
`#[must_use]`).

| Entry function                       | File                               | Guard form                    | Rollback scope                                         |
| ------------------------------------ | ---------------------------------- | ----------------------------- | ------------------------------------------------------ |
| `generate_method_ir`                 | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Slot table + span (three counters are not rolled back) |
| `generate_function_ir`               | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter_decl` | Same as above                                          |
| Nested function definition call site | `src/middle/lower/stmt.rs`         | `NestedBodyGuard::enter`      | Slot table + span + three counters                     |
| `generate_lambda_body_ir`            | `src/middle/lower/expr/closure.rs` | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_anon_binding_ir`           | `src/middle/lower/globals.rs`      | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_curry_innermost_func`      | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                          |
| `generate_curry_function_ir`         | `src/middle/lower/curry.rs`        | `NestedBodyGuard::enter`      | Same as above                                          |

- Frame removal occurs only in the two constructors (`enter` / `enter_decl`), and frame restoration
  only in `Drop`. While the guard is alive, it exclusively holds `&mut` access to the generator, so
  no second `&mut` is available in the scope; `?` and early returns all restore state through
  `Drop`.
- The fields involved are `next_temp` / `temp_high_water` / `cur_locals` / `cur_span` /
  `loop_stack`, carried by `SavedFrame` in `src/middle/lower/scope.rs`. From 7b.4 onward,
  `next_temp_reg` maintains only the named high-water mark (temporary-value slots belong to the
  linear-scan allocator; `temp_floor` was removed with the three reclamation paths).
- `enter_decl` does not roll back the three counters: after a function body or method body returns
  to the module-initialization flow, subsequent definitions continue from the nested body’s final
  value number. This is the constraint for zero drift in C1 snapshots and the interpretation that
  “the declaration side rolls back only the table.”

**Unified semantics and a single budget point (from 7b.4 onward)**: `finalize_code_body` in
`src/middle/lower/scope.rs` is the only table-extraction and budget point. It extracts the table
using `frame_slots = named_base + max_live`, reports E3014 with the function-body span when out of
range, and defines `MAX_REGISTERS = 255` exactly once in the repository. All six function-body
forms—function, method, lambda, anonymous binding, intermediate curry layer, and innermost curry
layer—use it for finalization; there is no second definition of “how many slots a function body
should have.”

**The three statement-level reclamation paths were removed (landed with 7b.4 under 7a.1,
2026-11-22)**: reclamation had been hand-copied in `generate_function_ir` / `generate_block_ir`
(with a `result_reg.is_none()` guard) / `generate_lambda_body_ir`. After the allocator took over
slot reuse, reclamation degenerated into an identity operation, so even the guard, the `temp_floor`
/ `saved_temp_floor` bookkeeping, and the loop entry/exit bookkeeping in `loops.rs` were removed.
Module init and top-level statements still use the old monotonic-slot path with `value_mode=false`
(they do not run the allocator); their slot numbers and table lengths shift with the number of named
slots in the function body (three snapshots measured; behavioral equivalence covered by 403/403).

**Consequences (current form)**: the guard exclusively holds `&mut`, and restoration has only one
implementation in `Drop`, so there is no writable location where a restore can be omitted. The
temporary-slot dependency on “one slot, multiple definitions” has disappeared along with the
reclamation paths: value slots are reused by the linear-scan allocator according to live intervals,
giving the single-definition criterion in `verify_ssa` a construction-side foundation.

### Defect Class 2: Semantic Reordering of `arg_regs` in `generate_call_expr_ir`

**Verified facts (as of the audit; current locations have been synchronized with the batch-c
decomposition under 7c).** `generate_call_expr_ir` is now located in `src/middle/lower/expr/call.rs`
(split out of `src/middle/core/ir_gen.rs`, which no longer exists), and is a single function. Its
signature accepts `func: &Expr` / `args: &[Expr]` / `named_args: &[(String, Expr)]` / `span: &Span`
/ `call_plan_id: PlanId` / `result_reg: Operand` / `instructions` / `constants` (`call_plan_id` is
the decision-consumption key from RFC-039 D20). Multiple branches share the same `Vec<Operand>` and
perform **semantic rewrites** (the line numbers below are from the audited version; after
decomposition, use the symbols to locate the code):

| Line        | Semantics                                                                                                                                                |
| ----------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `7395`      | Namespace call: flattened by `slots`, then recollected—named arguments reordered                                                                         |
| `7724`      | Struct construction: `final_args` unwrapped slot by slot, then recollected—fields reordered                                                              |
| `7835-7848` | Function call: named arguments reordered; `7838-7846` **adds a new register with value 0** for each missing slot (`next_temp_reg` + `Instruction::Load`) |
| `8000`      | `let final_args: Vec<Operand> = arg_regs.clone();`—cloned before emitting instructions                                                                   |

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

The comment at `7835-7848` states: “Uncovered slots: remain absent, and the type-checking stage
reports E1010. For runtime safety, fill with 0 (the normal path should never reach here).”

**Current state of named arguments (after narrowing in 4.9.9)**: before reordering, named arguments
are bound according to the **declaration-time formal-parameter name table** through the shared
criterion `arg_binding::bind_args_to_params`. The IR-side name table is obtained through
`lookup_param_info`, whose sources are this unit’s `fn_param_names`, cross-unit method candidate
groups (`method_param_info`, queried by the qualified name in `method_dispatch_name`), and the
module export surface. Cross-unit method arms without overload resolution do not carry named
arguments; the old behavior silently discarded them, and the known gap is recorded in 09 under 4.9.9
→ 4.9.10. The “fill with 0” behavior in the table above remains a runtime safety net for positional
arguments and fallback arms; the normal path is unreachable.

**This design has two kinds of risk**:

1. **Misalignment reports no error and only produces wrong values.** Each of the six branches
   independently determines the final order of `arg_regs`, and an incorrect ordering assumption
   anywhere will not cause a panic.
2. **Normalized snapshots are immune to this.** 07 already records this limitation: after the
   snapshot tool renames temporary values by first-occurrence order, “the third argument should have
   used the fifth register” is identical in the snapshot. **This class of defect does not even have
   the snapshot layer of criteria at the C4 stage.**

**Additional verification: the struct-construction path has no duplicate-slot guard for
reordering.** `final_args` at `7724` is populated by “positional arguments occupy their positions
first, then named arguments overwrite by field name,” with **no check such as `slots[idx].is_some()`
before overwriting**—unlike the namespace path, which has such a check at `7381`. When a named
argument silently replaces a positional argument, there is neither a panic nor a diagnostic. The
**argument evaluation order** (source order) also diverges from the final `arg_regs` order (field
declaration order). **The assertions in 7d.2 cover only the three “missing-slot” cases and do not
cover “duplicate slots.”** Named arguments in struct construction can still silently overwrite
positional arguments. This branch is reachable only in a state where type checking has already
reported an error but IR is still generated; on the type-checking side, rule ③ of the shared
criterion in `bind_record_ctor_args` already rejects this case with E1111. The gap is recorded in
the “7d legacy” section of [09](09-execution-wbs.md) and is not closed with 7d.

### Defect Class 3: Silent Failure of Cross-Layer Contracts Keyed by Span (**Eliminated**, 2026-10-13 / RFC-039 D20, WBS 4.5)

**Verified facts (at audit time).** The repository had **two** cross-layer contracts keyed by span:

| Contract               | Declaration                                                                                                                            | Production                                                                                                                | Transmission                                                                               | Consumption                                                                                                                  |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------- |
| `release_plan`         | ~~`ir_gen.rs:191` `HashMap<Span, Vec<String>>`~~ → now `HashMap<PlanId, Vec<String>>` (`ownership.rs:39`)                              | `ownership.rs:31` (`ReleasePlan::drops` field), `build_release_plan` (statement identity from the dispatched `walk_stmt`) | `typecheck/types.rs:38` ← transmitted by `checker.rs` ← `ir_gen.rs:360` (clone read point) | `ir_gen.rs:3103` (`ReleasePlan::consume`, the sole entry point; settlement-completion marker `:1095`)                        |
| `overload_resolutions` | ~~`ir_gen.rs:222` `HashMap<Span, String>`~~ → now `OverloadResolutions` (table and consumption ledger in one structure, `types.rs:62`) | `inference/expressions.rs:4550` (written by call-site `PlanId`; `inference/statements.rs` only forwards and merges)       | `typecheck/types.rs:62` ← assembled by `checker.rs` ← held in an `ir_gen.rs` field         | `ir_gen.rs:7697` (with binding), `7772` (without binding) (`OverloadResolutions::get`; settlement-completion marker `:1097`) |

The shape at audit time (`ir_gen.rs:1942`, **now nonexistent**) was:

```rust
// NLL Release: insert Drop instructions at statement boundaries
if let Some(vars) = self.release_plan.get(&stmt.span) {
```

`if let Some`—**if the lookup fails, it simply fails, with no else branch, assertion, or counter**.
If the two sides compute spans in different ways, **the Drop instruction silently disappears, with
zero errors**. The Drop sequence of refinement types is a central carrier of this project’s
ownership semantics (`ReleasePlan` is its implementation vehicle), yet that implementation was
silent.

`7420` / `7493` had the same form (`if let Some(mangled) = self.overload_resolutions.get(span)`),
causing overload resolution to fall back to default binding.

**Disposition (landed in 4.5)**: both keys were changed to the structural identity `PlanId`, and
consumption **records an entry on every hit** (the read and the accounting occur in the same call).
A non-empty difference set is reported at the sole settlement point as an **E-level `W1090`**—a
lookup miss is no longer silent. The implemented form and criteria appear in
[02](02-stage-contract.md) §2, “How Cross-Layer Contract Keys Are Implemented”; these line numbers
(`1942` / `7420` / `7493`) are retained as audit-time evidence, not as pointers to the current
implementation.

> **`method_def_ordinals` is not span-keyed (eliminated in 7c.3).** It was originally a
> `HashMap<String, usize>` that assigned `#N` suffixes according to the definition traversal order
> of `base_name`. Its risk was **different**: definition-order dependence—if generation order
> differed from type-checking registration order, the same function name could resolve to different
> targets. The implemented form is mechanism 3 under “Additional Mechanisms for Span-Keyed
> Problems”: definition names are produced once by type checking according to declaration identity,
> and lowering only consumes them.

### Defect Class 4: Implicit spawn/lambda Handshake (Eliminated in 7c.1)

**Eliminated.** Spawn and spawn-for previously required the caller to write `pending_env_vars` /
`pending_env_names` first, after which a synthesized lambda consumed them. Closure bodies separately
relied on `closure_captures` to decide whether a variable was read as an upvalue. These three fields
made correctness depend on call order and manual cleanup: nested synthesized closures could mistake
an outer local slot with the same name for a captured value, and an early return from closure-body
generation could leak capture state into subsequent unrelated lowering.

7c.1 consolidated synthesized AST into `middle/lower/synth.rs`, replacing the three shared fields
with an explicit `SynthEnv` and registering named captures as lexical upvalues. When a nested frame
exits, the symbol-table depth is restored, so error paths no longer leave capture state behind. See
the “`synth.rs` Boundary” section for the implemented structure.

### What SSA Will Not Solve (Stated Explicitly)

| Problem                                                               | Location                                                                                                                                         | Why SSA Does Not Solve It                                                                                                                                                                                                               |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `compile_pattern` complexity                                          | `ir_gen.rs:5390-5687`, **298 lines**, with 4 recursive calls (`5473` / `5504` / `5619` / `5640`), and an external call site at `5270`            | The dispatch complexity of pattern matching (union payload / tuple / struct / literal / nested) is **intrinsic to the algorithm**. SSA only turns guards into `JmpIfNot` plus `Phi`; it does not reduce the number of guards            |
| `eval_const_expr` complexity                                          | `ir_gen.rs:2298-2488`, **191 lines** (`2297` has `#[allow(clippy::only_used_in_recursion)]`, confirming self-recursion)                          | The expression coverage of constant folding is unrelated to SSA                                                                                                                                                                         |
| Span-keyed failure (**eliminated**)                                   | At audit time: `release_plan` (`1942`), `overload_resolutions` (`7420` / `7493`); after 4.5, `PlanId` keys + mandatory settlement                | **SSA does not touch this layer at all** (the conclusion remains unchanged). It was independently resolved by the obligation-ledger mechanism in [02](02-stage-contract.md); see mechanism 2 under “Disposition of Span-Keyed Problems” |
| Number of `Instruction` variants                                      | 75 (`Instruction` enum in `ir.rs`; includes `Phi` introduced in 7b.1a)                                                                           | SSA adds `Phi`, for a **net change of +1** (already landed). Variants correspond to bytecode opcodes or degrade to NOPs and do not decrease because of SSA; under option A, `Phi` is an IR-only pseudo-instruction and adds no opcode   |
| Definition-order dependence of `method_def_ordinals` (**eliminated**) | At audit time: `ir_gen.rs:224` / `369` / `1692-1702`; implemented in 7c.3, see mechanism 3 under “Additional Mechanisms for Span-Keyed Problems” | Similar to span-keying but with a different cause; definition names are now produced by type checking according to declaration identity, and lowering only consumes them                                                                |

## Target Design

### Definition of the SSA Shape

**Design judgment.** The target shape is as follows.

#### How the `Operand` Variants Change

The `Operand` enum in `ir.rs` has five variants. **Repository-wide measurements** (match counts
obtained with `git grep -c` and summed by file, over all of `src/` including tests; construction
counts refer to construction sites in value positions):

| Variant             | Repository-wide measurement                                                                                                                                                                      | Disposition                                                                                      |
| ------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------ |
| `Const(ConstValue)` | 35 files / 148 matches                                                                                                                                                                           | **Retained**, unchanged                                                                          |
| `Value(ValueId)`    | 7 files / 26 matches; introduced in 7b.1a with **0 production construction sites**; from 7b.2 onward, `next_temp_reg` is the sole production entry point (`src/middle/lower/scope.rs`)           | **Retained** (introduced in 7b.1a)                                                               |
| `Local(usize)`      | 29 files / 417 matches                                                                                                                                                                           | **Retained, but split semantically** (see below)                                                 |
| `Arg(usize)`        | 8 files / 11 matches                                                                                                                                                                             | **Retained** as the implicit definition at function entry (arguments are definitions in block 0) |
| `Global(usize)`     | 16 files / 26 matches                                                                                                                                                                            | **Retained**, unchanged                                                                          |
| `Temp(usize)`       | **0 construction sites** (the handling arm exists only in `OperandResolver::to_reg` and `is_register` in `codegen/operand.rs`, and was removed with the variant)                                 | **Removed** (dead variant, 7b.1a)                                                                |
| `Label(usize)`      | **0 construction sites**                                                                                                                                                                         | **Removed** (dead variant, 7b.1a)                                                                |
| `Register(u8)`      | **0 construction sites** (the comment at the original variant declaration said “Added for codegen,” but codegen uses `OperandResolver` in `codegen/operand.rs` and never constructs the variant) | **Removed** (dead variant, 7b.1a)                                                                |

`Local(usize)` is split into two variants because it currently carries **two mutually exclusive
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
and `ValueId` were landed in 7b.1a (`Operand` enum in `src/middle/ir/ir.rs`); the production side
(`next_temp_reg` producing `Operand::Value`) was landed in 7b.2 (see “Production Form” under “Value
Identification Method”).

#### `Phi` as a New `Instruction` Variant

```rust
/// Merge point: each predecessor basic block provides one definition of this value
/// incoming is ordered by ascending predecessor block label (guaranteed at construction time, for normalization)
Phi {
    dst: Operand,                                  // must be Operand::Value
    incoming: Vec<(usize, Operand)>,               // (predecessor label, value from that predecessor)
    span: Span,
},
```

There are three construction constraints (see the first layer of [07](07-equivalence-oracle.md)):

1. `incoming.len() == the number of predecessors of the block`.
2. The label set of `incoming` == the label set of those blocks in `blocks` whose `successors`
   contain this block’s label.
3. All `incoming` values have the same `MonoType` (**depends on the type representations having
   converged in 03**).

**Implementation status of `verify_ssa` (the first three constraints were completed in 7b.1b)**:
constraints 1 and 2 require the value table and block-level CFG, and were implemented in **7b.1b**
as separate “block-level predecessor count” and “predecessor label set” criteria. The predecessor
set is derived in reverse from `BasicBlock.successors` (`block_predecessors` in
`src/middle/ir/verify.rs`); a count mismatch reports only the count, while a set mismatch reports
the set, so the same defect is not reported twice. The per-input type-consistency criterion for
constraint 3 was implemented at the same time. Types come from the value table at `values[v].ty`,
**reusing the existing `types_compatible`**; no third type-compatibility check was introduced.
Convergence of the type representation remains the “Precondition 2 (Hard)” prerequisite; when it
occurs, `ValueInfo::ty` will still be `MonoType`. All three criteria use the violation category
`InvariantKind::PhiConsistency`.

**Three forms in which the type is unavailable (explicitly recorded, never silently allowed)**: an
empty value table means that no basis for judgment exists (the invariant form of module init /
top-level statements, using the `value_mode=false` path); a non-empty value table with an
out-of-range `ValueId` is a violation; and a non-`Value` operand (`Const` / `Local` / `Arg` /
`Global`) has no value-table type source and is not judged.

**Measured precondition (fulfilled in 7b.3)**: before 7b.3, every production construction of
`BasicBlock.successors` throughout the repository used `Vec::new()` (meaning that block-level
predecessors were always empty, and the predecessor-count and predecessor-set criteria were
initially carried by synthetic fixtures). **From 7b.3 onward, block-level `successors` are populated
for real by `partition_blocks` in `src/middle/ir/ir.rs` at every production construction point**—all
six in `lower` plus one synthetic function-body constructor in codegen use this sole entry point.
Lowering products include loop and branch blocks with multiple blocks, multiple outgoing edges, and
back edges—so the predecessor-count and predecessor-set criteria operate on real IR data. A
direct-driving test on real lowering output pins the registration/consumption closed loop. The
production construction count of `Phi` remains 0; production belongs to a later batch, and when it
lands it will be directly subject to these criteria.

7b.1a introduced only the variant: lowering has 0 production construction sites (and still has 0
today; production belongs to a later batch). The consumption side in `translator.rs` was
**implemented in 7b.3**: option A expands a Phi at block entry into a sequence of `Move`
instructions (each group placed at the entry of the merge block, existing `JMP`s between groups
skipping them, and incoming-edge jumps redirected to the start of the group for the corresponding
predecessor). The `Phi` arm of `translate_instruction` is an unreachable E8001 defensive arm (the
`executor` never sees `Phi`).

**Disposition of the guard issue at `3632-3638`**: the reclamation in the current
`generate_block_ir` has an `if result_reg.is_none()` guard (the comment at `3626-3631` explains that
sibling argument temporaries in the expression-operand position may need to live across blocks).
After SSA conversion, this guard is **no longer needed**—temporary values are no longer rolled back,
and sibling arguments that live across blocks hold their own `ValueId`, which cannot be affected by
a rollback. **This is a place where SSA conversion genuinely simplifies the code, rather than merely
renaming it.**

#### Value Identification Method

**Design judgment**: do not perform promotion to memory (mem2reg), do not use virtual-register
numbering, and **perform explicit renaming only**. The reasons are:

- YaoXiang’s `&` / reference / ownership semantics make “which slots can be promoted to memory” a
  **type-system problem**, not a CFG problem. It has been verified that `LocalSlot::ty: MonoType` in
  `ir.rs` carries complete type information, but determining whether a given `MonoType` can be
  promoted to memory requires the converged type representation from 03 and coordination with
  refinement-type rules. **Performing mem2reg before 03 would be guessing.**
- Explicit renaming only requires changing the return-value semantics of `next_temp_reg()` in one
  place (`src/middle/lower/scope.rs`) and removing the three rollbacks; it **does not touch the
  control flow of any lowering algorithm**.

**Value-table shape (implemented in 7b.1b)**: `FunctionBody::Code` gains `values: Vec<ValueInfo>`,
where:

```rust
pub struct ValueInfo {
    pub ty: MonoType,
    /// Debug name (from the eliminated named slot); None means a pure temporary value
    pub debug_name: Option<String>,
    pub defining_block: usize,   // label of the basic block containing the definition
}
```

The accessors mirror the existing accessors (`impl FunctionIR` in `src/middle/ir/ir.rs`): `values()`
is read-only and returns an empty table for `TypeDecl` (mirroring `locals()`); `values_mut()` is
mutable and panics for `TypeDecl` (mirroring `blocks_mut()`).

**Production form (implemented in 7b.2)**: `next_temp_reg()` returns `Operand::Value(ValueId)` and
registers one `ValueInfo` in the current function body’s value table (`next_temp_reg` in
`src/middle/lower/scope.rs`). The implementation details are:

- **Counter isolation**: `ValueId` is issued by an independent counter, `next_value: u32`. Each
  function body starts at 0, increases monotonically, and is never rolled back; `NestedBodyGuard`
  saves and restores it together with the value table (one set per function body). The three
  statement-level reclamation paths only roll back `next_temp` (slots) and do not touch
  `next_value`; each curry layer resets independently (one `FunctionIR` per layer). Module init and
  top-level statements have no value table—when `value_mode=false`, `next_temp_reg` falls back to
  the old `Local` slot allocation, leaving the init sequence unchanged.
- **Source of `ty`** (uses only information already available to lowering; no new type decider is
  introduced): literals use `ConstValue::mono_type()` (converging with the verifier’s constant-type
  mapping into a single source); variables and calls query the type-checking result and the bound
  function’s return type at the `generate_expr_ir` entry point; comparisons, logical operations, the
  string family, and forward propagation are completed at function-body finalization according to
  instruction semantics. When unavailable, the value becomes an **explicit unknown
  `MonoType::TypeRef("?")`** (no silent `Int(64)` placeholder is used; `LocalSlot.ty` is never
  read). Across 232 snapshots, 9,425 values were measured: 7,080 had real types and 2,345 were
  explicitly unknown (24.9%), with unknowns concentrated in calls, field accesses, indexing, and
  container construction.
- **`defining_block`**: takes the current block label at generation time. **Block partitioning was
  implemented in 7b.3** (the real lowering of a `while` body contains multiple blocks), but this
  field still uses the generation-time `cur_block_label` (currently always 0), so it does not yet
  match the actual defining block. When 7b.4 regenerated the 232 snapshots, this field was not
  changed (the `@block` entry in the `values` section did not drift). Correction must occur in the
  same batch as regeneration of the `values` section and is **explicitly handed over to the `Phi`
  production batch**.
- **`debug_name`**: always `None` (named variables remain `Local` and are not migrated into the
  value table).
- **Indexing**: `value_slots: Vec<usize>` (index = `ValueId`) has the same indexing as `values` and
  records the value-to-frame-slot mapping. From 7b.4 onward, it is recomputed by the linear-scan
  allocator in `src/middle/lower/regalloc.rs` according to live intervals
  (`frame_slots = named_base + max_live`); codegen’s `OperandResolver` only consumes it and never
  allocates.

`values` and `locals` coexist: `locals` holds addressable named variables (which may have multiple
definitions), while `values` holds single-definition SSA values. **The presence of `locals` does not
violate SSA**—it is the “storage” portion outside SSA (LLVM’s alloca model).

**Separation from `LocalSlot::origin`**: these are **two different dimensions** and must not be
conflated. `LocalSlot::origin` (the **slot-identity** field introduced on the origin side in 2.1.4,
recording the generation frame `FrameId` to which the slot belongs) answers “which frame owns this
slot?”; `ValueInfo.defining_block` answers “in which basic block is this SSA value defined?” Value
identity belongs to `ValueInfo`, and slot identity belongs to `LocalSlot::origin`. 7b.1b only added
the value table and **did not change `LocalSlot::origin`** (measured as zero changes).

#### Change-Volume Estimate

| Item                                                             | Estimate                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ---------------------------------------------------------------- | ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `next_temp_reg` modification                                     | ~15 lines                             | Single function in `src/middle/lower/scope.rs`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| Removal of three statement-level reclamations                    | −15 lines                             | `1954-1959` / `3632-3638` / `4737-4742`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| Consolidation of 6 save/restore paths into RAII                  | Net ±0 lines                          | See “Itemized Disposition Table”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `ir.rs` structural changes                                       | +120 to +180 lines                    | `ValueId` / `Phi` / `ValueInfo` / value table; **7b.1a landed the first two and 7b.1b the latter two** (measured: `src/middle/ir/ir.rs` 7b.1a +37/−3, 7b.1b +36/−0 ⇒ cumulative +73/−3; `normalize.rs` +22/−5; `verify.rs` 7b.1a +63/−14, 7b.1b +162/−13 ⇒ cumulative +225/−27)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Add `Phi` arm to `translator.rs`                                 | +25 to +40 lines (pending 7b.3)       | One of the existing 50 `translate_*` functions                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| `executor/`                                                      | **Zero changes**                      | Option A: `Phi` is an IR-only pseudo-instruction expanded by `translator.rs` into a Move sequence and never enters bytecode (Decision 3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Call sites changing temporary values to produce `Operand::Value` | Mechanical replacement (pending 7b.2) | **Measured** (`git grep -c` summed by file over all of `src/`, including tests): `Operand::Local(` occurs 415 times in 28 files, of which `src/middle/lower/` contains 332 occurrences in 14 files; the single production point for temporary values is `next_temp_reg`. **7b.2 measurement (baseline revision remeasurement and net landed change)**: `next_temp_reg()` has 140 call sites in 14 files; the `result_reg: usize` parameter chain covers 35 functions plus 3 `Option<usize>` result positions; `src/middle/lower/` contains 342 occurrences of `Operand::Local(`. Code-only changes across `src/` total +23,319/−12,495, of which regeneration of 232 IR snapshots accounts for +21,866/−11,950, while source and tests net +1,453/−545 (mechanical replacement, normalize rendering, mono projection, and six direct-driving tests; this also includes 5 generated error-code artifacts committed with the change) |

### Itemized Disposition Table

| Defect class                                                | Eliminated by SSA?         | Disposition                                                                                                                                                                                                                                                                                                                                                                                                    | Criterion                                                                                                        |
| ----------------------------------------------------------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| **1. Multiple definitions and manual save/restore**         | **Yes (resolved in 7b.4)** | The 7 nested-function-body entry points are consolidated into `NestedBodyGuard<'a>` in `src/middle/lower/scope.rs` (`Drop` restores `cur_locals` / `loop_stack` / `cur_span` and counters), so “forgetting to restore” becomes a compile error; the three statement-level reclamations were removed with 7b.4 (the allocator reuses slots by live interval), and temporary values no longer occupy `next_temp` | First-layer “inner isolation” invariant in 07 + `verify_loose`/`verify_ssa`                                      |
| **1b. Inconsistent semantics**                              | **Yes (landed)**           | Unified under `finalize_code_body` in `src/middle/lower/scope.rs`: the table is extracted using `frame_slots`, and the E3014 budget check occurs at the same point with the function-body span; all six function-body forms are covered; `MAX_REGISTERS` is defined in exactly one place in the repository                                                                                                     | Corpus differential + zero snapshot drift                                                                        |
| **1c. Criteria for the three statement-level reclamations** | **Yes (landed in 7b.4)**   | The three reclamations, the `result_reg.is_none()` guard in `generate_block_ir`, and the `temp_floor` bookkeeping were removed; slot reuse belongs to the linear-scan allocator in `src/middle/lower/regalloc.rs` (`frame_slots = named_base + max_live`)                                                                                                                                                      | C4: behavioral equivalence (403/403) + invariants                                                                |
| **2. Semantic reordering of `arg_regs`**                    | **Partially**              | SSA turns “using the wrong register” into “using the wrong value ID,” which dominance checks can catch, but **the reordering logic itself remains**. Actual elimination depends on function decomposition: each of the 6 branches performs its own `push`, while ownership of `arg_regs` remains at the top of the function                                                                                    | First-layer dominance invariant (snapshots are immune)                                                           |
| **3. Span-keyed failure**                                   | **No**                     | SSA does not touch it. See “Additional Mechanisms for Span-Keyed Problems”                                                                                                                                                                                                                                                                                                                                     | `test_release_plan_spans_consumed` in 07                                                                         |
| **4. Implicit ordering dependency**                         | **No**                     | See “`synth.rs` Boundary”                                                                                                                                                                                                                                                                                                                                                                                      | Guaranteed by code structure and review; the original gate script was canceled by the user’s 2026-11-24 Ruling D |
| `compile_pattern`, 298 lines                                | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                  | —                                                                                                                |
| `eval_const_expr`, 191 lines                                | No                         | See “What SSA Will Not Solve”                                                                                                                                                                                                                                                                                                                                                                                  | —                                                                                                                |
| 75 `Instruction` variants                                   | No (+1, landed)            | `Phi` was introduced in 7b.1a; under option A it is an IR-only pseudo-instruction and adds no opcode                                                                                                                                                                                                                                                                                                           | —                                                                                                                |

### Register Allocator: Custom Implementation or Existing Crate?

**Verified facts (decisive)**:

1. `Operand::Register(u8)` has **0 construction sites throughout the repository**—the variant is no
   longer present in the `Operand` enum in `ir.rs` (removed in 7b.1a).
2. The backend is not a register machine—`OperandResolver` in `src/middle/passes/codegen/operand.rs`
   resolves `Operand::Local` and `Operand::Arg` to `u8`, with an upper limit of 255 (exceeding it
   reports E3014). Since 7b.4, `Operand::Value` is resolved by the allocator’s `value_slots` output
   to a frame slot (`>255` reports E3014; a missing mapping reports E3017 with the instruction
   span).
3. `translator.rs` (`src/middle/passes/codegen/translator.rs`, 1,577 lines, 50 `translate_*`
   functions, with function bodies distributed across `101-1558`) outputs
   `BytecodeInstruction::new(opcode, operands)`. Opcodes come from `src/backends/common/opcode.rs`
   (83 constants).
4. `src/backends/interpreter/executor/ops/` is the interpreter’s opcode-dispatch family.

**Conclusion**: these so-called “registers” are **operand-stack slot indices, not physical
registers**. The target machine **has no finite register file, no register pressure, and no need for
spilling or splitting**.

**Evaluation of three options**:

| Option                                             | Assessment                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| -------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `regalloc` / `regalloc2` (from the rustc lineage)  | **Not adopted.** Both take rustc’s `Function` trait plus MIR’s `Place`/`Operand` abstractions as input. An adapter for YaoXiang IR would need to implement the complete traits (CFG, liveness, spill slots, scratch), requiring **500+ lines of adapter code for zero benefit**—because there is no real register file to color. rustc itself uses only linear scan at this point (when `enable-llvm` is disabled).                                                                                                                                            |
| `graph-alloc` family                               | **Not adopted.** The same reasoning applies, and the API is less stable.                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| **Custom linear scan (simplified Chaitin–Briggs)** | **Adopted (landed in 7b.4).** What YaoXiang actually needs is to map every `ValueId` to a non-conflicting `u8` stack slot according to its live interval (`OperandResolver` already has the `u8` contract and E3014 upper limit). Implemented in `src/middle/lower/regalloc.rs`: block-level `successors`, backward dataflow, closed intervals, Phi predecessor exits, and pinned fixed slots; `frame_slots = named_base + max_live`, with out-of-range results returned as `Budget` and reported as E3014 by `finalize_code_body` (with the declaration span) |

**Measured implementation (7b.4)**: the two corpora that previously exceeded the limit (354 / 323
monotonic slots) have measured frame slots of **15 / 24** after allocation (344 / 304 values); the
remaining corpora are behaviorally equivalent at 403/403. From that point onward, E3014 means only
“frame slots after allocation >255.” Block-level layout and liveness facts were extracted into
`src/middle/lower/liveness.rs` (shared by value-slot allocation and value-release facts), with
back-edge forms exposed through the `wrapped` set. The `Phi` production batch must still remeasure
`defining_block` (listed together with back-edge forms as a precondition). **Overflow handling**:
the `u8`/255 limit is still handled as an error by the budget gate. This document does not solve the
case of “a function has too few registers”; that is a downstream consequence of `compile_pattern`
recursion depth.

The dev-dependencies at `Cargo.toml:37-39` are only `criterion` / `proptest`; there is no regalloc /
petgraph / graphlib in `[dependencies]`. Introducing any such crate would expand the dependency
surface.

### Local Release Facts (#614)

**Statement of semantics**: `Instruction::Drop { src: Operand::Local(slot) }` means that “the holder
of this local slot will no longer read it.” It is **a release fact**, not “the object currently
occupying the slot is destroyed at this instant.” The interpreter’s `DROP` is a no-op (the Nop group
in `src/backends/interpreter/executor/ops/control.rs`), so it has no effect on VM corpora. When
consumed by AOT, it is handled according to AOT’s ownership model (release the object currently in
the slot and write zero), premised on “the same slot is not read after its Drop.”

**Release-point criteria** (`build_release_plan` in `src/frontend/core/sema/layers/ownership.rs`):
every local binding has **exactly one** release fact across the entire IR—

- Ordinary bindings: at the **exit of the scope in which they were declared**—when `walk_stmts`
  exits a scope, it assigns `VarOp::Drop` to the `PlanId` of that scope’s last statement (RFC-009
  §RAII, “automatic release at scope exit”);
- `for` iteration variables: at the **end of each iteration** (SPEC syntax §3.9.1, “after each
  iteration ends, the binding created in that iteration is destroyed”)—`walk_for` places both
  Declare and Drop inside the back edge; if the loop body is empty, it falls back to the boundary of
  the `For` statement itself;
- Formal parameters do not enter the plan (they are released by the caller); moved bindings do not
  enter the plan (ownership has been transferred).

**Borrow-token consumers are not release boundaries**: automatic borrowing (`&T` arguments) creates
a transient read token for the argument variable and registers a consumer at the call node. Before
the fix, `build_release_plan` also treated “the statement containing the token’s last consumer” as a
release boundary, causing a release every time a borrow was passed. Token liveness serves only
borrow-conflict detection (E2018/E2014) and does not participate in ownership release.

**Binding forms outside the production surface**: destructuring assignment (`a, b = ...`) and the
iteration variable of `spawn for` currently have no release facts and are treated as leaks; they did
not have them previously either, so this is not a gap introduced by #614.

**Measured implementation (#614)**: across 233 corpus snapshots, `Drop %N` decreased from 1,156 to
802 (function bodies 1,147 → 793; the module-init section remains unchanged at 9); slots with 2 or
more releases decreased from 199 to 0, and the maximum for a single slot decreased from 15 to 1.
Every slot in an IR has exactly one release fact. The 78 IR snapshot files were regenerated;
`test_release_plan_spans_consumed` still has an empty difference set (D41/W1090). See the criteria
in `src/middle/ir/tests/local_release.rs`.

### Value Release Facts (#591)

**Statement of semantics**: `Instruction::Drop { src: Operand::Value(v) }` means that “the IR will
no longer read this value,” not “the object is destroyed at this instant.” AOT consumes it according
to its ownership model (RC records one fewer owner; the scalar path remains a NOP); the
interpreter’s `DROP` is a no-op (`src/backends/interpreter/executor/ops/control.rs`), so this fact
has no effect on VM corpora.

**Release-point criteria** (`plan_value_releases` in `src/middle/lower/release.rs`, issued
**before** slot allocation):

- After the value’s last use within its block;
- And the value **does not live out of the block** (`v ∉ live_out[b]`)—a `Phi`’s `incoming` is
  recorded in the predecessor’s `live_out`, so it is not mistaken for a use inside the merge block;
- A value returned by `Ret` escapes, and no instruction can be inserted after a terminator, so none
  is issued when the anchor is a terminator;
- A back edge / use-before-def (`Liveness::wrapped`) issues no release for the entire value—linear
  “last use” is not the last use on all paths, and releasing early is a class-D silent wrong value.

**Conservative boundaries where no release is issued**: values with no users (dead defs); values
used only as a `Phi` incoming value (used at the predecessor exit, with no use point in the
successor block, so a safe landing point would require edge splitting); and `wrapped`.

**Insertion order**: `Liveness::analyze` → `plan_value_releases` → `apply_value_releases` (insert
`Drop`, reindex the absolute targets of `Jmp`/`JmpIf`/`JmpIfNot` using the old-to-new flattened
indices, and rebuild blocks through `partition_blocks`) → `allocate_value_slots`. Release insertion
precedes allocation because `Drop` is an ordinary use (`use_operands` includes `src`), and liveness
intervals and the backend must see the same facts. Jump targets must be reindexed after insertion
because the target is an **absolute flattened index within the function** (the coordinate contract
of `partition_blocks`).

**Measured implementation (#591, phase two)**: across 232 snapshots, `Drop vN` increased from 1,802
to 2,737 (including 899 instances / 67 functions with multiple blocks); `locals_total` did not
change (no increase in frame slots); and the corpus differential was empty at 412/412.

### Decomposition of `generate_call_expr_ir` (Landed in 7d.1)

Before decomposition, this was a single 920-line function (746 lines at audit time; 920 lines after
moving into `middle/lower/expr/call.rs`) responsible for six forms of call. The implemented form is:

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

**Two corrections to two assumptions in the earlier draft**: ① The original design assumed that “SSA
has reduced `arg_regs` to one `ValueId` per argument, and the 6 branches only push without
reordering”—this premise does not hold in the current tree; C1 requires order preservation, so the
implementation retains three reordering paths (`set_regs` / `collect_regs_in_slot_order` /
`bind_named_slots`), all consolidated into `CallArgs` rather than scattered across branches. ② The
original names `emit_bound_call` / `emit_struct_ctor` / `emit_curried_call` / `emit_method_call` do
not match the six implemented names; this table is authoritative.

**Consolidated inline copies** (eliminated during decomposition rather than moved verbatim):
positional-argument evaluation 5→1, named-argument slot insertion 2→1, reconstruction in slot order
2→1, and positional/named index conversion 4→1.

**Assertion-based handling of “fill with 0” in 7d.2**: the three identical `unwrap_or_else` branches
that emitted `Load 0` now return the existing **E3005** (`ErrorCodeDefinition::ir_internal_error`),
carried by `CallArgs::require_complete_slots` rather than the draft’s `fill_missing`. The **only
retained** zero value is in the empty `Pair(Int)()` constructor—this is legal zero initialization
under SPEC §4.3, and the `generic_constructor.yx` corpus asserts `z.first == 0`.

**Criteria**: the pure-relocation portion has C1 snapshot zero-diff and byte-for-byte equality
across all 412 corpus entries; the assertion-based portion uses C4 (four new direct-driving cases,
red under the old implementation and green under the new one).

### Function-Valuing of Local Lambda Bindings (#599, Landed)

`f = (x: Int) => x + 1` is a **function-value binding**: the name’s static type is
`Fn{parameters, return position}`, and the call site performs an indirect call through the function
value. The implemented form (`Assign` arm in `src/middle/lower/stmt.rs` and
`src/middle/lower/expr/closure.rs`) is:

- The lambda body is still lifted into a named function, and recursive and static call forms are
  unchanged;
- The lifted function’s return position takes the **tail-value type of the function body** (RFC-010a
  rule ①: the value of a function body is its tail expression). An unannotated lambda previously
  always recorded `Void`, contradicting an `Int` `Ret` at the body’s tail; when the tail-value type
  cannot be obtained consistently and deterministically, it remains `Void` and is not guessed;
- The binding site emits `MakeClosure` into that binding’s local slot and registers
  `Fn{parameters, return position}` in `local_fn_value_types` (`src/middle/lower/mod.rs`);
- When sema’s local types have not converged, the `Var` arm of `expr_value_type` uses this fact, so
  the `CallDyn` callee value has a concrete function-value type—AOT checks each parameter and return
  position, and the value table does not record an unconverged type;
- The call site changes from a name-based `Call` to a `CallDyn` (`is_static_fn_name` treats a local
  binding as a value).

**Boundary**: a local lambda binding with an explicit `Fn` annotation remains a static `Call` (with
the return position supplied by the annotation). A partial implementation header
(`f: (a: Int, b: String, c: Bool) -> Int = (a, c) => a`) has call argument positions that differ
from the lifted function’s parameter positions. A static `Call` ignores the extra positions, while
converting it to a function value would change the call contract, so this is outside the criterion
for this item.

**Criteria**: `src/middle/ir/tests/local_lambda_value.rs` directly verifies the lifted function’s
return position, the landing site of `MakeClosure`, and both ends of the `CallDyn` type (direct call
/ passed as an argument / nested call / binding again inside a lambda body); the
`tests/yaoxiang/01-syntax/functions/lambdas.yx` corpus snapshot is regenerated in the same commit,
and the same source is asserted to succeed in both VM execution modes in
`src/middle/lower/expr/tests/closure.rs`.

### Completing Closure-Body Types for Returned Closures (#600, Landed)

For `make: () -> ((Int) -> Int) = () => (x) => x + 1`, the returned closure previously had two type
gaps: the value type of the closure body’s (`closure_0`) final expression was explicitly unknown
(`TypeRef("?")`), and the `MakeClosure` destination in the curry wrapper
(`make: () -> (Int) -> Int = { (x) => x + 1 }`) was also unknown. AOT rejects the code with a
location at both “closure-body value type is explicitly unknown” and “unsupported type,” making
`make()(2)` unable to produce usable IR.

The root cause is that sema’s `local_var_types` is keyed by **name**, and inferred parameter types
often stop at type variables. Lowering itself knows the parameter declaration types (annotation /
return position of an inner Fn / sema’s lambda result type), but did not use them for `Var` reads in
the body.

The implemented form (`src/middle/lower/scope.rs`, `expr/closure.rs`, `stmt.rs`, and `curry.rs`) is:

- **In-frame parameter-slot types** (`frame_slot_types`, slot number → `MonoType`): after
  `register_local`, the parameters of all six function-body forms are registered with their declared
  types. Only **actual sources** (author annotation / declaration of the same position / sema’s
  lambda result type) are registered; the `Int(64)` placeholder serves only frame layout and is not
  written to the value table. The frame boundary is saved and restored as a whole by
  `NestedBodyGuard`.
- **Upvalue capture types** (`frame_upvalue_types`, upvalue index → `MonoType`): before
  `MakeClosure`, the environment operands at the closure-creation site (value-table type /
  outer-frame parameter-slot type / constant / global-slot declaration type) are finalized, giving
  `LoadUpvalue` in the body a type fact; an untyped capture remains explicitly unknown.
- **`Var` arm of `expr_value_type`**: sema is authoritative once converged; otherwise, the current
  frame’s type ledger is queried by **binding location** (slot number / upvalue index), so same-name
  shadowing cannot mix types; if still unavailable, it falls back to #599’s local function-value
  table and sema’s unconverged type. If none can be obtained, the result is explicitly unknown and
  is not guessed.
- **Curry wrapper return value**: the `MakeClosure` destination type is the next layer’s signature.
  The parameter table comes from `curry_layer_param_types` (derived from the same source as the next
  layer’s `FunctionIR` `params`), and the return position comes from
  `MonoType::from(layer.return_type)`, so the value-table type agrees item by item with the next
  layer’s real signature, and the `CallDyn` callee value can be checked.

**Boundaries**: closures that capture outer values are still within AOT’s phase-2 rejection surface
(environment pointers); this item only adds IR type facts. The **result type of calls inside a
closure body** still belongs to the call-site fact from sema (the #593 surface). Parameters with
neither an annotation nor a declaration source—such as the free parameters of an unannotated local
lambda—remain explicitly unknown, and placeholders are not treated as types.

**Criteria**: `src/middle/ir/tests/returned_closure_body.rs` directly verifies the value type of the
closure body’s tail `Ret`, the function-value type of the `MakeClosure` destination, and both ends
of the `CallDyn` type (parenthesized return / curry chain / two-level return / captured function
parameter); `src/middle/lower/expr/tests/closure.rs` asserts that four forms behave identically in
the Embedded and Standard execution modes; snapshot drift (`paren_return_fn`, `curry_value_fix`,
`closure*`, `generics/*`, `imports`, and 15 others) was regenerated in the same commit and manually
checked item by item: only explicit unknowns were filled in with types from existing sources, and no
instruction was rewritten.

### The `synth.rs` Boundary: Turning Implicit Callbacks into an Explicit Synthetic-AST Boundary

**Implemented form**: `src/middle/lower/synth.rs` is the only module in L3/L4 production code
permitted to construct `ast::Expr` / `ast::Stmt` / `ast::Type`. Pattern matching, read-only queries,
and test fixtures do not count as synthesis. The current production synthesis points are the
Lambda/Stmt for spawn and the Lambda for spawn-for, all of which pass through this module.

AST nodes do not carry the lowering environment, so `SynthEnv` is not an AST field, and AST helpers
do not pretend to consume it. It contains runtime environment operands and capture names, and
callers pass it explicitly to `generate_expr_ir_with_env` together with the synthesized node:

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

- Spawn and spawn-for construct `SynthEnv` and pass it explicitly into lowering with the synthesized
  Lambda; they no longer prewrite `pending_env_vars` / `pending_env_names`. The total environment
  slot count is derived from `env_vars.len()`, and named upvalues are offset from the end of the
  anonymous prefix; consequently, the anonymous iteration value of spawn-for, outer captures, and
  parameters each occupy their intended positions.
- Ordinary lambdas complete the environment through the existing free-variable collector. List
  comprehensions, nested Lambdas, and nested spawn traverse the same collector, while generator
  variables and nested parameters are excluded by lexical scope.
- The closure body registers `SynthEnv` as `BindingLocation::Upvalue` in the existing symbol table.
  Variable reads and namespace-shadowing queries share this lexical binding and no longer read
  `closure_captures`.
- A nested closure first reads the outer upvalue through `capture_operand`, then passes the value
  into the inner environment; an outer local slot with the same name cannot be mistaken for a
  captured value.
- `NestedBodyGuard` records the symbol-table depth on entry and truncates it to that depth on exit,
  including an early return through `?`, so capture bindings do not leak into subsequent unrelated
  lowering.
- Sema’s expression-body function check parameterizes existing inputs with
  `body_stmts + expression_body + span`, directly calls `check_expr`, and reuses tail validation; it
  no longer synthesizes a Block/Stmt/Expr, and there is no reverse sema→middle/lower dependency or
  additional architectural exception.
- SpawnFromList uses the same `env + [anonymous item]` argument layout in Embedded and Standard, and
  injects the same environment as upvalues. The anonymous iteration value is fixed at env[0], named
  captures are read after the anonymous prefix, and parameters start after the entire environment.
- Dual-runtime behavior tests explicitly call main() and separately assert, inside a spawn-for task,
  both the no-capture item value and the item-plus-outer-capture value; the no-capture form also
  covers the regression restoration introduced by 74febd1f. IR assertions and actual execution are
  recorded separately, and zero drift across the 403 existing corpus entries is not presented as
  behavioral coverage of this form.

**Criteria**: D22’s AST-synthesis boundary is guaranteed by code structure—L3/L4 production code
constructs `ast::Expr` / `ast::Stmt` / `ast::Type` only in `src/middle/lower/synth.rs`; pattern
matching, read-only queries, and test fixtures do not count as synthesis; synthesis sites outside
`synth.rs` are rejected by review. The original `scripts/ci/check-synth-boundary.py` and the CI
`synth-boundary` job were removed under the user’s 2026-11-24 Ruling D and are no longer maintained
as automatic scanning gates: heuristic token scanning cannot cover arbitrary legal use / alias /
re-export forms (after successive gap-closing attempts, it was still bypassed by `pub type`
re-exports), and its maintenance cost exceeds its benefit.

D1/D2: `SynthEnv` and `BindingLocation` are both new internal types introduced in this batch, not
reused existing types. The former centralizes the production-side environment operands, named items,
and slot derivation into one explicit parameter; the latter promotes the former
`SymbolEntry.local_idx` to a distinguishable Local/Upvalue location. The alternatives are to
continue passing three shared fields (which cannot prevent nested overwrites and erroneous residue)
or to pass only `Vec<Operand>` (which cannot express the correspondence between the anonymous prefix
and named captures); both were rejected for correctness reasons. The new concepts are not synonymous
with existing AST or consumption-ledger concepts, and they require neither import aliases nor
conversion tables.

### Disposition of Span-Keyed Problems (the Parts SSA Cannot Solve)

**Design judgment.** Three independent mechanisms, ordered by cost:

**Mechanism 1: Consumption-coverage assertion (mandatory, lowest cost; superseded by a stronger form
on 2026-10-13).** 07 defines `test_release_plan_spans_consumed` (now settled by `PlanId`). This
document originally proposed turning it into a **runtime counter**, rather than only a test; the
implemented form is stronger—**a consumption ledger (`ConsumptionLedger<K>`) plus a sole settlement
point (E-level `W1090`)**. It adds no diagnostic code and does not rely on an internal counter in
ir_gen to prove itself:

```rust
// ir_gen.rs:341 vicinity
// Record how many plans typecheck passed in
self.release_plan_total = type_result.release_plan.drops.len();
// On each hit at :1942, self.release_plan_hit += 1;
// At the end of generate_module_ir (after assign_defs):
//   if self.release_plan_hit < self.release_plan_total {
//       return Err(/* New diagnostic code: E3xxx NLL release plan was not consumed by IR */);
//   }
```

**Why this works**: `drop()` instructions for non-`ref` locals are runtime-observable through
destructor side effects, but **“the Drop that should have been emitted was not emitted” may not
immediately crash under YaoXiang’s current value semantics and Arc/Rc model**—which is precisely why
it was silent. Counting turns “silent” into “detectable.”

**Mechanism 2: Change span keys to `DefId` or explicit plan IDs (**landed on 2026-10-13**): RFC-039
D20 / WBS 4.5 implements this mechanism as a `PlanId(u32)` structural-identity key plus mandatory
consumption settlement; see the implemented form in [02](02-stage-contract.md) §2, “How Cross-Layer
Contract Keys Are Implemented.”** The fundamental fix is **not to use Span as a key**. `Span` is a
source location and may drift due to macro expansion, `include`, or multi-file merging. `FunctionIR`
already has a `def: Option<DefId>` field (`ir.rs:677`), demonstrating that DefId is available at the
IR layer. **Design judgment**: introduce `PlanId(u32)` for `ReleasePlan` and `overload_resolutions`,
assigned by ownership / overload resolution at production time, and match them by `PlanId` during IR
consumption. **This belongs to the obligation-ledger (`Obligations`) scope of 02 and should be
implemented together with [02](02-stage-contract.md), not in this document.**

**Mechanism 3: Definition-order dependence of `method_def_ordinals` (independent small item,
**landed on 2026-11-25**).** The field was originally a `HashMap<String, usize>`, with a key of the
unqualified `"{type_name}.{method_name}"`, assigning mixed `#N` names according to definition
traversal order. If type checking’s registration order differed from lowering’s definition order,
methods with the same name could resolve to different targets. **Implemented form**: type checking
**produces the names once**, at the same point where it registers overload candidates, as
`method_def_ir_names: HashMap<PlanId, String>` (bare or mixed `#N` names), and passes them to IR
generation through `TypeCheckResult`. The key is the **method declaration statement’s `PlanId`**
(AST structural identity, the same model as D20)—`DefId` is not allocated until the end of lowering
in `assign_defs`, so it does not exist on the type-checking side. Lowering only reads the name by
declaration identity, and **a miss reports a loud E3005 failure** (it does not fall back to the bare
name, because that would disguise “the definition name and call name did not come from the same
source”). The mutable counter and its write site were removed, and the definition name no longer has
a second derivation entry point.

### Tracking Hard-Coded Discarding

The original `impl From<BytecodeFile> for BytecodeModule` (now `src/middle/bytecode/mod.rs`)
contained three hard-coded discards. After the 7e review, there are **two genuine losses and one
false positive**:

| Location (old line number) | Field                | Original value                                 | Review conclusion                                                                                                                                                                                                                                                                                                                      |
| -------------------------- | -------------------- | ---------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `bytecode.rs:2312`         | `upvalue_count`      | `0` // Not stored in BytecodeFile              | **Genuine loss**: the closure upvalue-slot count becomes zero after a `.42` round trip; persisted with v5 (7e.1)                                                                                                                                                                                                                       |
| `bytecode.rs:2315`         | `exception_handlers` | `Vec::new()` // Not implemented yet            | **False positive**: the field has no producer and no consumer, and the language layer has no throw/try/catch (RFC-030 records `Throw` as reserved at the bytecode layer, while RFC-036 rejects the in-process catch boundary) ⇒ there is no “lost data”; it is a dead field and is not persisted. **Removed under P10 S6.1 (6753bbe)** |
| `bytecode.rs:2341`         | `globals`            | `Vec::new()` // Not stored in BytecodeFile yet | **Genuine loss**: the global table (names + types) becomes zero after a round trip; persisted with v5 (7e.3), using the same carrier and function signature as `MonoType` (7e.4)                                                                                                                                                       |

**Criterion (Decision D52)**: an empty table with no producer is not lost data; it is a dead
path—the same criterion as D32. Only a table with a producer that is not persisted constitutes data
loss. Therefore, `2312` / `2341` were brought into P7 batch e (7e); `2315` is not persisted and, as
a dead field, **was removed under P10 S6.1 (6753bbe)** (`THROW` remains a separate item pending a
decision). A single version bump covers the two genuine losses (`VERSION` 4→5, D17). `.42` is a
build artifact, and cross-version compatibility is not a goal.

**The third format distortion in the same 7e batch**: the `.42` type-number table was irreversible
and collision-prone—`Int(64)` and `Float(32)` both used `9`, and `Float(64)` was read back as
`TypeRef("_")`. The number table was made reversible and collision-free (7e.4), and the writer now
rejects unknown bit widths and compile-time FFI types loudly.

## Detailed Design

### Knock-On Effects of IR Structural Changes

#### `src/middle/ir/ir.rs`

| Change                                                                    | Location                                      | Nature                                                                                            |
| ------------------------------------------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Add `ValueId(u32)` type                                                   | File header (`ValueId` definition)            | New (**landed in 7b.1a**)                                                                         |
| Remove `Temp` / `Label` / `Register` from `Operand`; add `Value(ValueId)` | `Operand` enum definition                     | **Variant additions/removals** (**landed in 7b.1a**)                                              |
| Add `Phi` variant to `Instruction`                                        | End of the `Instruction` enum (`Phi` variant) | **+1 variant** (**landed in 7b.1a**; the enum now has 75 variants)                                |
| Add `values: Vec<ValueInfo>` to `FunctionBody::Code`                      | `FunctionBody::Code`                          | +1 field (**landed in 7b.1b**)                                                                    |
| Add `ValueInfo` struct                                                    | `ValueInfo`                                   | New (**landed in 7b.1b**)                                                                         |
| `all_instructions` / `blocks` / `blocks_mut` / `locals`                   | Accessors of the same name                    | Add `values()` / `values_mut()` accessors (**landed in 7b.1b**, mirroring the existing accessors) |

The `pub use ...ast::Type` at the file header is **not changed by this document**—it belongs to the
scope of [03](03-type-unification.md). However, `ValueInfo::ty` must use the **converged single type
representation**.

#### `src/middle/core/bytecode.rs` (2,422 lines)

| Change                                                                        | Location                              | Nature                                                                                            |
| ----------------------------------------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------------------------------- |
| Add `Phi` to `BytecodeInstr`, or use the “expand to Move at runtime” strategy | `127-554` (currently **66** variants) | +1 or +0 variants (see below)                                                                     |
| Add a `Phi` arm to `opcode()`                                                 | `558`                                 | Mandatory (exhaustive match over `BytecodeInstr`)                                                 |
| Add a `Phi` arm to `size()`                                                   | `649`                                 | Mandatory                                                                                         |
| Add a `Phi` arm to the `From<BytecodeFile>` decoding match                    | `943-2350`                            | Mandatory                                                                                         |
| Correct `upvalue_count: 0`                                                    | `2312`                                | Fixed as part of this document (in-memory format; persistence requires a version bump, see below) |

**The bytecode shape of `Phi` requires a design decision**. There are two options (**design
judgment: option A is recommended**, for the reasons under “Key Decisions and Rationale”):

- **A (recommended): `Phi` is an IR-only pseudo-instruction**, expanded by `translator.rs` into a
  sequence of `Move { dst: vreg, src: incoming[i] }` instructions at the beginning of the block,
  selected by predecessor-block index. **No opcode is added**, and the `.42` format does not change.
  The cost is increased bytecode size (one copy per predecessor).
- B: Add a `PHI` opcode plus predecessor-index encoding, and maintain register versions on jumps in
  the interpreter. **This requires changes to the `executor/` state model, the `.42` format, and the
  version number.** The only benefit is smaller output.

The decisive reason for choosing A is that a `.42` format change would trigger version-number issues
and a full compatibility discussion, **whereas A’s size cost is irrelevant in interpreted-execution
scenarios** (the interpreter executes Moves, not Phis).

#### `src/middle/passes/codegen/translator.rs` (1,577 lines, 50 `translate_*`, distributed across `101-1558`)

| Change                                          | Location                                                                                                                         | Nature                                                                                       |
| ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| Dispatch `Operand::Value(v)`                    | `OperandResolver` (`codegen/operand.rs`)                                                                                         | Add arm                                                                                      |
| Translate `Instruction::Phi`                    | In the dispatch match, before `Free`(533)                                                                                        | New branch that expands into a Move sequence (option A)                                      |
| Existing 9 NOP degradations **remain in place** | `533` Free / `631` Dup / `632` Swap / `655-657` UnsafeBlockStart+UnsafeBlockEnd / `658-660` PtrFromRef+PtrDeref+PtrStore+PtrLoad | **Verified as 9 instructions**: `655-657` covers 2 variants, and `658-660` covers 4 variants |

**SSA conversion does not reduce the number of NOPs.** These 9 degradations reflect gaps between IR
expressiveness and bytecode expressiveness; SSA conversion does not touch them.

#### `src/backends/interpreter/executor/`

With option A, `executor/` requires **no changes**—`Phi` disappears at the `translator.rs` stage and
is never visible to the interpreter. **This is the second decisive reason for choosing A.**

`BytecodeInstr::Switch` at `executor/ops/control.rs:90` has an active implementation, but **no**
`Switch` / `BrTable` / `JumpTable` variant exists in `ir.rs` (measured: all three names have zero
matches in `ir.rs`)—this is a **reverse gap**: the bytecode layer has instructions that the IR layer
cannot produce. It does not affect this document, but it is recorded here because it shows that “IR
→ bytecode” is not surjective.

The dispatch match in `executor/debug.rs:194` likewise requires no changes (there is no new opcode
under option A).

### Compiler Change List

**File by file and function by function.** All line numbers are the **starting points** for the
changes (verified by measurement):

| No. | File                                                                      | Location                                                                       | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `src/middle/ir/ir.rs`                                                     | `Operand` enum definition                                                      | Add/remove `Operand` variants (**landed in 7b.1a**: remove `Temp` / `Label` / `Register`, add `Value(ValueId)`)                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 2   | `src/middle/ir/ir.rs`                                                     | End of the `Instruction` enum (`Phi` variant)                                  | Add `Instruction::Phi` (**landed in 7b.1a**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 3   | `src/middle/ir/ir.rs`                                                     | `FunctionBody::Code`                                                           | Add `values` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 4   | `src/middle/ir/ir.rs`                                                     | `ValueInfo`                                                                    | Add `ValueInfo` (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 5   | `src/middle/ir/ir.rs`                                                     | `values()` / `values_mut()` accessors                                          | Add accessors (**landed in 7b.1b**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 6   | `src/middle/ir/ir.rs`                                                     | `pub use ast::Type`                                                            | **Do not change `pub use ast::Type`** (within the scope of [03](03-type-unification.md); recorded only)                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 7   | `src/middle/core/ir_gen.rs`                                               | `884-891` `next_temp_reg`                                                      | Return `Operand::Value`, increasing monotonically without rollback (**landed in 7b.2**: `next_temp_reg` in `src/middle/lower/scope.rs` produces `Operand::Value(ValueId)`; an independent `next_value` counter was added, starts at 0 per function body, and the three statement-level reclamations only roll back `next_temp`, not it)                                                                                                                                                                                                  |
| 8   | `src/middle/core/ir_gen.rs`                                               | `1954-1959`                                                                    | **Remove** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 9   | `src/middle/core/ir_gen.rs`                                               | `3632-3638`                                                                    | **Remove** statement-level reclamation (including the `result_reg.is_none()` guard)                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 10  | `src/middle/core/ir_gen.rs`                                               | `4737-4742`                                                                    | **Remove** statement-level reclamation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 11  | `src/middle/core/ir_gen.rs`                                               | `1745-1759` / `1819-1822`                                                      | Replace with an RAII guard (`generate_method_ir`, entry `1677`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 12  | `src/middle/core/ir_gen.rs`                                               | `1858-1866` / `2026-2029`                                                      | Replace with an RAII guard (`generate_function_ir`, entry `1830`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 13  | `src/middle/core/ir_gen.rs`                                               | `2116` / `2180`                                                                | Replace with an RAII guard (`generate_curry_innermost_func`, entry `2105`)                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 14  | `src/middle/core/ir_gen.rs`                                               | `2224-2229` / `2284-2288`                                                      | Replace with an RAII guard (`generate_curry_function_ir`, entry `2209`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 15  | `src/middle/core/ir_gen.rs`                                               | `2768-2777` / `2820-2851`                                                      | Replace with an RAII guard (`generate_anon_binding_ir`, entry `2759`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 16  | `src/middle/core/ir_gen.rs`                                               | `4686-4695` / `4767-4774`                                                      | Replace with an RAII guard (`generate_lambda_body_ir`, entry `4678`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 17  | `src/middle/core/ir_gen.rs`                                               | `1987-2000`                                                                    | Extract the E3014 check into `check_register_budget()`, shared after the semantics at `1798`/`2001` are unified                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 18  | `src/middle/core/ir_gen.rs`                                               | `1798`                                                                         | `take_cur_locals(param_types.len())` → `take_cur_locals(self.temp_high_water)`, eliminating inconsistent semantics                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 19  | `src/middle/core/ir_gen.rs`                                               | `248-249`                                                                      | Remove the comment contract (now enforced by the type system), replacing it with an explanation pointing to `verify`                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 20  | `src/middle/lower/loops.rs`                                               | `generate_spawn_for_ir`                                                        | Change to call `synth::synth_closure` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 21  | `src/middle/lower/expr/spawn.rs`                                          | `generate_spawn_expr_ir`                                                       | Change to call `synth::synth_closure`; remove writes/clears of shared pending fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 22  | `src/middle/lower/expr/closure.rs`                                        | `generate_lambda_expr_ir`                                                      | Read `SynthEnv` from the input rather than using `mem::take` on shared fields (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 23  | `src/middle/lower/{mod,scope}.rs`                                         | Symbol table and `NestedBodyGuard`                                             | Remove the `closure_captures` field; use `BindingLocation::Upvalue` lexical binding and restore by depth (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                                            |
| 24  | `src/middle/lower/expr/{access,closure}.rs` + `query.rs`                  | Variable and namespace queries                                                 | Replace `closure_captures.contains_key` with lexical-upvalue lookup; materialize captures uniformly through `capture_operand` (**landed in 7c.1**)                                                                                                                                                                                                                                                                                                                                                                                       |
| 25  | `src/middle/core/ir_gen.rs` (audit-time path)                             | `341` + `1942`                                                                 | ~~Add span-keyed consumption counting~~ → covered by 4.5’s `PlanId` consumption ledger (read and accounting in one operation, settlement W1090); 7c.2 verified zero triggers, with no code change                                                                                                                                                                                                                                                                                                                                        |
| 26  | `src/middle/lower/{mod,stmt}.rs`, semantic side `sema/{checker,types}.rs` | `generate_method_ir` definition name + authoritative `TypeCheckResult` mapping | Make `method_def_ordinals` read-only (**landed in 7c.3**: type checking produces the mixed name according to the declaration `PlanId`, and lowering only reads it)                                                                                                                                                                                                                                                                                                                                                                       |
| 27  | `src/middle/lower/expr/call.rs` + `container.rs`                          | Audit-time `ir_gen.rs:7269-8014`                                               | Decompose into `CallArgs` + 6 `emit_*` functions (**landed in 7d.1**: `eb13cac`; the main function at `call.rs:479-568` only dispatches)                                                                                                                                                                                                                                                                                                                                                                                                 |
| 28  | `src/middle/lower/expr/call.rs`                                           | Audit-time `ir_gen.rs:7838-7846`                                               | Change the “fill with 0” fallback to return the existing E3005 (**landed in 7d.2**: `e246d6d`; the legal zero value for empty construction is retained)                                                                                                                                                                                                                                                                                                                                                                                  |
| 29  | `src/middle/lower/synth.rs`                                               | **New**                                                                        | Synthetic-AST boundary                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 30  | `src/middle/ir/verify.rs`                                                 | **New** (first layer of [07](07-equivalence-oracle.md))                        | `verify_loose` / `verify_ssa`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 31  | `src/middle/passes/codegen/translator.rs`                                 | Dispatch match                                                                 | Translate `Instruction::Phi` (**landed in 7b.3**: option A expands it at **block entry**—`plan_phi_edges` / `emit_phi_prologue` emit a `Move` group per predecessor, existing `JMP`s between groups skip them, and incoming-edge jumps are redirected to the group start by `(predecessor, merge-block first instruction)`; the `Phi` arm of `translate_instruction` was reduced to an unreachable E8001 defensive arm—a single return position cannot hold multiple Moves distributed by predecessor, so reaching it is a loud failure) |
| 32  | `src/middle/passes/codegen/operand.rs`                                    | `36-45` / `72-77`                                                              | Add the `Operand::Value` resolution arm; remove the `Temp` arm (`39-45`) (**landed in 7b.2**: `to_reg(Value(v))` looks up `FunctionBody::Code.value_slots[v]` → `u8` (`>255` reports E3014; a missing mapping reports E3017 with the instruction span); removal of the `Temp` arm was landed first in 7b.1a)                                                                                                                                                                                                                             |
| 33  | `src/middle/core/bytecode.rs`                                             | `127-554`                                                                      | **Unchanged under option A** (`Phi` does not enter bytecode)                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 34  | `src/middle/core/bytecode.rs`                                             | `558` / `649` / `943-2350`                                                     | **Unchanged under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 35  | `src/middle/core/bytecode.rs`                                             | `2312`                                                                         | Correct `upvalue_count: 0`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 36  | `src/backends/interpreter/executor/**`                                    | —                                                                              | **Zero changes under option A**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 37  | `src/middle/lower/regalloc.rs`                                            | **New**                                                                        | Linear-scan allocator (**landed in 7b.4**; `allocate_value_slots(blocks, values, named_base, pinned, limit)` handles only intervals and slots, with liveness facts obtained from `liveness.rs`; it returns `value_slots` and `frame_slots = named_base + max_live`; an out-of-range result returns `Budget`, and `finalize_code_body` reports E3014)                                                                                                                                                                                     |
| 38  | `scripts/ci/check-synth-boundary.py`                                      | **Canceled**                                                                   | The boundary sentinel script was canceled by the user’s 2026-11-24 Ruling D; do not create a replacement                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 39  | `src/middle/lower/liveness.rs`                                            | **New**                                                                        | Sole implementation of block-level layout and backward liveness facts (`live_in`/`live_out`, definition/use points, last use within a block, and `wrapped`); shared by value-slot allocation and value-release facts                                                                                                                                                                                                                                                                                                                     |
| 40  | `src/middle/lower/release.rs`                                             | **New**                                                                        | Value-release facts (#591): CFG liveness criteria, insertion, and jump-target reindexing; phase one covers the straight-line subset, and phase two extends it to the CFG                                                                                                                                                                                                                                                                                                                                                                 |

### Backward Compatibility: the Version Number of the `.42` Format

**Verified fact**: the `.42` on-disk format **already has a version-number
mechanism**—`src/middle/passes/codegen/bytecode.rs:14-16` defines `MAGIC = 0x59584243` (“YXBC”) and
`VERSION: u32 = 4`; these are written to the header (`:342-343`) and checked when reading
(`:454-467`, reporting “unsupported bytecode version” if they do not match).

**Design judgment (a direct consequence of option A)**:

- `Phi` is expanded into a Move sequence at the `translator.rs` stage and **does not produce a new
  opcode**.
- The 83 constants in `opcode.rs` have **zero changes**, `opcode_name()` (`120`) is unchanged, and
  the decoding match (`bytecode.rs:943-2350`) is unchanged.
- The `.42` field layout has **zero changes**, and `VERSION` remains 4. Old `.42` files can still be
  read by the new binary, and new `.42` files can still be read by the old binary. **SSA conversion
  itself does not require a version bump.**

**The only scenario requiring a version bump is the correction of `2312 upvalue_count`** (Decision
D17: fix it, and handle it together with the version bump): adding an `upvalue_count` field to
`BytecodeFunction` and writing it in the encoder is a **new format field**, so `VERSION` is raised
from 4 to 5. The existing version check on the reading side rejects old files according to existing
behavior—`.42` is a build artifact (`main.rs:671`), and cross-version read compatibility is not a
goal, so the version bump needs no additional migration mechanism. The allocated but unused opcode
values (D32/D34’s `Switch` / `TailCall`) are reclaimed together with the bump.

## Implementation Essentials

### Batch Strategy

There are four batches. **Every item within a batch has an independent commit, independent criteria,
and an independent revert.** In the table below, “change items” refers to the item numbers in
“Compiler Change List” above.

| Batch       | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Change items                 | Criteria                                                                                                                                                                | Revert point                                                                                                                                                       |
| ----------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Batch a** | Break multiple definitions: remove the 3 statement-level reclamations → replace 6 save/restore paths with RAII guards → unify semantics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | 8–10 (first) → 11–16 → 17–18 | Removing reclamation: **C4** (behavioral equivalence + first-layer dominance invariants). RAII and semantic unification are pure relocations: **C1** snapshot zero-diff | One commit per item; `git revert` is the rollback                                                                                                                  |
| **Batch b** | Switch to the SSA shape: `ir.rs` structural changes + mechanically change temporary values to produce `Operand::Value` → `Phi` arm in `translator.rs` (option A) → linear-scan allocator. Within the batch, WBS level-three tasks run serially: 7b.1a (`Operand` variant convergence + introduction of the `Instruction::Phi` variant, **landed**) → 7b.1b (`FunctionIR` / `BasicBlock` / type-annotation fields, **landed**) → 7b.2 (`next_temp_reg` produces `Operand::Value`, **landed**) → 7b.3 (`Phi` arm in `translator.rs` + population of `BasicBlock.successors`, **landed**) → 7b.4 (linear-scan allocator + removal of the 3 statement-level reclamations, together with 7a.1, **landed**) | 1–5, 7 → 31–32 → 37          | **C4**: behavioral equivalence + all of `verify_ssa` green + `.42` round-trip tests                                                                                     | The `ir.rs` changes **must occupy a commit by themselves** (the type changes affect compilation throughout the repository and cannot be rolled back incrementally) |
| **Batch c** | Make implicit contracts explicit: `synth.rs` boundary → verify the existing consumption ledger (no code change) → make `method_def_ordinals` read-only (the sentinel script was canceled by the user’s 2026-11-24 Ruling D)                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | 20–24, 29 → 25 → 26          | **C4**: behavioral equivalence; the consumption counter must have zero triggers on the new diagnostic (otherwise a real mismatch exists)                                | Independent commit                                                                                                                                                 |
| **Batch d** | Decompose `generate_call_expr_ir` + turn the “fill with 0” fallback into an assertion (**landed**: 7d.1 `eb13cac`, 7d.2 `e246d6d`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | 27–28                        | Pure-relocation portion: **C1** snapshot zero-diff. Assertion-based portion: **C4** corpus differential + first-layer verifier                                          | Independent commit                                                                                                                                                 |

**Three ordering dependencies within the batches cannot be exchanged**:

1. Batch a’s “remove reclamation” comes after batch b’s `ir.rs` changes (removing the 3
   statement-level reclamations landed with 7b.4 and the linear-scan allocator, with 7a.1 executed
   together)—first make `next_temp` increase monotonically, so that `ValueId` has the semantic basis
   for “single definition” (this semantic becomes valid only after 7b.2’s change of `next_temp_reg`
   to produce `Value` and 7b.3’s `Phi` arm land).
2. Batch b’s `Phi` arm must precede batch d’s decomposition—otherwise, the decomposition would carry
   the old `arg_regs` ordering assumptions unchanged into the new file.
3. Batch d must come last—it depends on the first two batches having already reduced `arg_regs`
   semantics to “one independent `ValueId` per argument.”

**Position relative to RFC-039**: all four batches fall within **P7** of RFC-039, and the criterion
tiers (`verify_loose` / `verify_ssa`) are established by P2. The batches are **serial**, but there
are no couplings among 8–10 / 11–16 / 17–18 within batch a other than ordering constraints.

### Hard Preconditions

**Precondition 1: criterion baseline.** The `verify_loose` mode of the first-layer verifier in
[07](07-equivalence-oracle.md) **must first pass on the existing non-SSA IR** before batch a may
begin.

Reason: the criterion for SSA conversion is C4 (behavioral equivalence + invariants). If the
invariant verifier itself cannot pass on the existing IR before the transformation, then every
acceptance step in batches a–d lacks an executable criterion and can rely only on corpus
differentials—yet corpus differentials are **precisely insensitive** to defect classes 1/2/3 (as
argued under “Alternative A” in 07). **This is a genuine ordering constraint.**

**Precondition 2: type-representation convergence.** [03](03-type-unification.md) must complete the
convergence of `pub use ast::Type` at `ir.rs:3` and remove the `From<MonoType> for IrType` bridge at
`bytecode.rs:2353`. **Otherwise, `ValueInfo::ty` would introduce a third type-compatibility check.**

### Rollback Strategy

- Each change is an independent commit, with `git revert` granularity equal to change-item
  granularity.
- The `ir.rs` structural changes in batch b are **the only changes that cannot be rolled back
  incrementally** (type changes affect compilation throughout the repository). Therefore, they must
  **occupy a commit by themselves**, and batch a must already be green with a revertible baseline
  before that commit.
- **Do not use a feature flag.** Reason: additions and removals of `Operand` variants cannot be
  isolated by a runtime switch; a feature flag would cause CI to stop testing the other path over
  the long term—a recurrence of the “test wiring depends on human memory, and corruption occurs
  silently” problem recorded in RFC-039.

### Expectation Management: a Net Increase of 900–1,600 Lines

**This must be stated up front, or implementation will be questioned midway because “the line count
did not decrease.”**

| Item                                   | Line-count change                                                                                                                                                                          |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Starting point                         | `ir_gen.rs` **8,448**                                                                                                                                                                      |
| Remove 3 statement-level reclamations  | **−15**                                                                                                                                                                                    |
| Replace 6 save/restore paths with RAII | Net ±0 (the RAII guard definition is about +20 lines, while use sites fall from 22 lines to about 12)                                                                                      |
| Modify `next_temp_reg`                 | +5                                                                                                                                                                                         |
| Decompose `generate_call_expr_ir`      | **+40 to +80** (signature and parameter-passing overhead for the 6 `emit_*` functions; this is the typical cost of a pure-relocation decomposition—**decomposition increases line count**) |
| Span-keyed consumption counter         | +15                                                                                                                                                                                        |
| Make `method_def_ordinals` read-only   | +20                                                                                                                                                                                        |
| New `synth.rs` file                    | +80 to +120                                                                                                                                                                                |
| New `verify.rs` file                   | +400 to +600 (the first layer of 07, although it is within this document’s scope, is counted separately)                                                                                   |
| New `regalloc.rs` file                 | **+500 to +1,000** (measured at 271 lines in 7b.4)                                                                                                                                         |
| **Total**                              | **`ir_gen.rs` approximately 8,448 → 8,600–8,800; including the new files, a net increase of 900–1,600 lines**                                                                              |

**The early expectation of “8,448 → 5,000–6,000” was incorrect.** The measured projection points in
the opposite direction. The reason must be explained:

1. **The core benefit of this document is not fewer lines; it is eliminating an entire class of
   defects that “fail incorrectly without reporting an error.”** The 6 manual save/restore paths (22
   lines) become about 12 lines plus a guard type after SSA + RAII—**the line count is almost
   unchanged, but “forgetting to restore” changes from a possibility into a compile error**.
2. **Pure-relocation decomposition necessarily increases line count.** Decomposing the 746-line
   `generate_call_expr_ir` into 7 functions requires repeating signatures (the function already has
   `#[allow(clippy::too_many_arguments)]`, `7268`), `&mut self` binding, and error propagation.
   **“Splitting the file to reduce line count” is a misconception**—it reduces cognitive load, not
   physical line count.
3. **The new verifier and allocator are net additions.** These two components (approximately
   900–1,600 lines) are precisely **the carriers of the benefit**.

**An honest statement of the net benefit**:

> In terms of line count, this document is highly likely to produce a **net increase**. The benefit
> lies in **verifiability**—turning defects that “fail incorrectly without reporting an error” into
> invariants that fail the build. If line count is used as the acceptance criterion, this document
> will fail; the correct acceptance criteria are those in the “Batch Strategy” section.

**This stage intentionally increases the amount of code in `ir_gen.rs`.** The 2026-10-03 decision
canceled all line-count / size gates (see Prohibition 2 in [08](08-maintenance-mechanism.md));
therefore, **no line-count exemption list is needed**—the legitimacy of the increase follows from
the separation-of-responsibilities argument: SSA conversion extracts “register allocation +
definition discipline” from lowering into standalone modules, trading increased code size for the
elimination of the manual discipline behind the 6 save/restore paths and the `arg_regs` semantic
reordering, where “misalignment reports no error and only produces wrong values.”

## Key Decisions and Rationale

### Three Core Decisions

**Decision 1: Temporary-value strategy—remove the three statement-level rollbacks so that single
definition becomes a mathematical consequence of construction.** The current rollback (`1954-1959` /
`3632-3638` / `4737-4742`) exists to reuse temporary slots. Removing them makes `next_temp` increase
monotonically, and every temporary slot naturally has exactly one definition point. **The criterion
is consistent, but the guards differ** (`3632` has a `result_reg.is_none()` guard, while the other
two do not); these hand-copied differences disappear as well. The cost is increased slot
occupancy—`temp_high_water` already has a 255 upper-limit check (`1992-2000`) as a safeguard.

**Decision 2: Do not perform mem2reg; perform explicit renaming only.** The reasons are given under
“Value Identification Method”: YaoXiang’s `&` / reference / ownership semantics make “which slots
can be promoted to memory” a type-system problem that requires the converged type representation
from [03](03-type-unification.md). **Performing mem2reg before 03 would be guessing.** Explicit
renaming only requires changing the return-value semantics of one `next_temp_reg` plus removing the
three rollbacks; it does not touch the control flow of any lowering algorithm.

**Decision 3: Adopt option A for `Phi` (an IR-only pseudo-instruction expanded into a Move
sequence).** `executor/` and the `.42` format have **zero changes**, limiting the regression surface
to L3. The decisive reason is that a `.42` format change would trigger version-number issues and a
full compatibility discussion, whereas A’s size cost is irrelevant under interpretation (the
interpreter executes Moves, not Phis). The cost is that `Phi` is not visible in `dump_bytecode`;
when entering the C1/C2 stages, note that the third layer of 07 compares it.

### Rejected Alternatives

**A. Perform the entire decomposition at once (SSA + decomposition + `synth` boundary + allocator
simultaneously). Rejected.** This violates the core principle of 07: criteria must be tiered by
category. Mixing all four batches into one PR mixes pure-relocation changes with C4 changes, making
snapshot drift impossible to attribute—when a snapshot changes, it is impossible to tell whether the
decomposition moved something incorrectly or whether SSA changed something incorrectly. **Rollback
granularity degrades from “change item” to “everything.”**

**B. Split the files first, then optimize ordering. Rejected.** Splitting eliminates no root cause:
the 6 manual save/restore paths remain scattered across 10 files, and the `arg_regs` semantic
reordering still requires manual reasoning. Worse, **splitting first loses the opportunity to
“establish the criteria before making changes”**—the split produces a large line-level diff that
mixes into the diff of later SSA changes and invalidates review. This has the same root cause as the
8 orphan test trees recorded in 06-cleanup-inventory.md (1,005 lines / 78 tests that never run):
**with the wrong order, every subsequent step accelerates work based on an incorrect foundation.**

**C. Introduce an intermediate SSA layer without changing the existing lowering. Rejected, but
recorded as “a third option that was once considered.”** The shape is to leave `ir_gen.rs` unchanged
and add a pass that converts its non-SSA IR into SSA IR. **The advantage** is that lowering is
untouched and rollback is easy. **Reasons for rejection**: (1) It does not eliminate the root cause
of defect class 1—the three statement-level reclamations remain in `ir_gen.rs`, and the 6
save/restore paths remain separated by 59–161 lines. A conversion pass can merge multiple
definitions into `Phi`, but **it cannot repair “an inner function’s name leaking into the outer
function”**—that is a `cur_locals` save/restore error occurring before the IR shape exists and is
therefore invisible to a conversion pass. (2) It turns SSA into a second representation—the
repository already has the precedent of 3 parallel type representations, and this project’s core
lesson is that **“boundaries exist only in human awareness.”** (3) `verify_loose` would become a
permanent burden.

**D. Keep the current implementation and only add a verifier. Rejected as the sole solution, but it
is a component of this document.** Alternative B in RFC-039 reaches the same judgment: a gate can
prevent regression but cannot repair the current implementation. **What D can accomplish must
nevertheless be stated clearly**: D can **catch instances** of defect classes 1/2/3 (provided the
verifier covers dominance, type consistency, and inner isolation), but it cannot catch defect class
4 (`closure_captures` leakage)—that requires a cross-function liveness assertion beyond the function
boundary of `verify(&ModuleIR)`. **Therefore, D is not an alternative to this document; it is a
prerequisite.**

## Known Limitations and Risks

### Risks

- **A net code increase of 900–1,600 lines** (new `verify.rs` / `regalloc.rs`). **This is not itself
  a risk**—the 2026-10-03 decision canceled line-count / size gates, and the scale issue is
  addressed through separation of responsibilities (see Prohibition 2 in
  [08](08-maintenance-mechanism.md)). The increase is justified by the fact that it replaces the
  manual discipline behind the 6 save/restore paths and the `arg_regs` semantic reordering, where
  “misalignment reports no error and only produces wrong values.”
- **The “single definition” check in `verify.rs` is meaningless in the non-SSA shape**
  (`Operand::Local` permits multiple definitions)—07 already records this limitation, and
  `verify_loose` is its degraded mode before this batch.
- **Removing statement-level reclamation changes the temporary-slot allocation pattern** (executed
  in 7b.4, together with 7a.1): after reclamation is removed, slots are reused by the linear-scan
  allocator according to live intervals, so **the allocation result changes**—this is precisely why
  C4 must genuinely run across the full corpus; the measured 403/403 differential was empty.
- **`u8` / 255 slot limit**: the two corpora that exceeded the limit after reclamation
  (`string_ops.yx` with 354 monotonic slots, `list_comp.yx` with 323 monotonic slots) are compressed
  by the allocator to frame slots of **15 / 24**; the budget gate now reports E3014 only when the
  allocated frame genuinely cannot fit (with the function-body declaration span), rather than
  incorrectly rejecting based on the “cumulative temporary count.”
- **Benefits must be recorded alongside the risks**: turning “errors that cannot be tested” into
  “invariants that can be tested”; no backend changes (`executor/` and `.42` remain unchanged); no
  changes to `Instruction` semantics (all 76 → 77 variants are retained, and all 50 `translate_*`
  functions are retained); incremental delivery is possible (every item can be reverted
  independently).

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 Decision Register](../../rfc/accepted/039-compiler-architecture.md) (D1–D50) for the
> item-by-item decisions. **This document leaves no pending items.**

## See Also

### Documents

- [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md) — the
  overarching framework; four-layer model, criterion tiers, and P1–P10 execution order
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — **hard precondition**; definition of the C4
  category, `verify_loose` / `verify_ssa`, three criterion layers, and the limitation whereby
  snapshots are immune to `arg_regs`
- [03-type-unification.md](03-type-unification.md) — **hard precondition**; convergence of 3
  parallel type representations
- [02-stage-contract.md](02-stage-contract.md) — the `Obligations` ledger; ownership of the
  `ReleasePlan` `PlanId` conversion
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — 8 orphan test trees; a cautionary example of
  “creating the directory first and then failing to wire it up”

### Code Locations

**IR definitions**

- `src/middle/core/ir.rs:3` — `pub use ...ast::Type` (within the scope of
  [03](03-type-unification.md))
- `src/middle/core/ir.rs:12-20` — `Operand`, 7 variants
- `src/middle/core/ir.rs:47-533` — `Instruction`, 76 variants (54 with `dst: Operand`, 3 with
  `dst: Option<Operand>`)
- `src/middle/core/ir.rs:624-628` — `BasicBlock` (including `successors`)
- `src/middle/core/ir.rs:636-642` — `FunctionBody::Code` (including `entry` / `locals`)
- `src/middle/core/ir.rs:653-659` — `LocalSlot` (including `scope_depth` / `ty`)
- `src/middle/core/ir.rs:677` — `FunctionIR::def: Option<DefId>` (the feasibility basis for the
  `PlanId` scheme)
- `src/middle/core/ir.rs:689-719` — accessors such as `all_instructions`

**Defect class 1 (multiple definitions and save/restore)**

- `NestedBodyGuard` in `src/middle/lower/scope.rs` — save/restore for the 7 nested-function-body
  entry points (`Deref`/`DerefMut` + `Drop`)
- `finalize_code_body` in `src/middle/lower/scope.rs` — sole table-extraction + E3014 budget point
  (`MAX_REGISTERS = 255`); combines block partitioning, slot allocation, and table extraction
- `take_cur_locals` in `src/middle/lower/scope.rs` — called only inside `finalize_code_body`
- `next_temp_reg` in `src/middle/lower/scope.rs` — maintains the named high-water mark
  (temporary-value slots belong to `regalloc.rs`)
- `src/middle/lower/regalloc.rs` — linear-scan allocator (sole production point for `value_slots`
  and `frame_slots`)
- `generate_function_ir` / `generate_block_ir` in `src/middle/lower/stmt.rs` and
  `generate_lambda_body_ir` in `src/middle/lower/expr/closure.rs` — statement-level reclamation
  removed in 7b.4; slots are now reused by the allocator
- `rebase_jump_targets` in `src/middle/lower/stmt.rs` — the “jump target exists” invariant in 07

**Defect class 2 (`arg_regs`)**

- `src/middle/core/ir_gen.rs:7268` — `#[allow(clippy::too_many_arguments)]`
- `src/middle/core/ir_gen.rs:7269-8014` — `generate_call_expr_ir` (746 lines)
- `src/middle/core/ir_gen.rs:7395` / `7724` / `7835-7848` / `8000` — three semantic reorderings and
  a clone
- `src/middle/core/ir_gen.rs:7838-7846` — silent “fill with 0” fallback

**Defect class 3 (span keying)** — the following are **audit-time** evidence pointers (after the 4.5
key migration, the `release_plan` / `overload_resolutions` keys have been converted to `PlanId`; see
[02](02-stage-contract.md) §2, “How Cross-Layer Contract Keys Are Implemented,” for current
pointers; `method_def_ordinals` was eliminated in 7c.3 by mechanism 3)

- `src/middle/core/ir_gen.rs:191` / `222` / `224` — declarations of the three cross-layer fields
- `src/middle/core/ir_gen.rs:341` / `1942` — writing and consumption of `release_plan`
- `src/middle/core/ir_gen.rs:7420` / `7493` — consumption of `overload_resolutions`
- `src/middle/core/ir_gen.rs:369` / `1691-1700` — initialization and sole write point of
  `method_def_ordinals` (keyed by the unqualified `"Type.method"`; **the field was deleted in
  7c.3**, and these are audit-time evidence)
- `src/frontend/core/typecheck/types.rs:31` / `56` — the two fields in the transmission structures
- `src/frontend/core/typecheck/layers/ownership.rs:26-32` / `2574` / `2786` — definition and
  production of `ReleasePlan`
- `src/frontend/core/typecheck/checker.rs:1282` / `1440` / `1447-1448` — cross-layer transmission
- `src/frontend/core/typecheck/inference/expressions.rs:4366` / `statements.rs:2758` / `2857` —
  production of `overload_resolutions`

**Defect class 4 (implicit ordering dependency)**

- `src/middle/core/ir_gen.rs:4143` / `4245-4256` — AST synthesis and callback for
  `generate_spawn_for_ir`
- `src/middle/core/ir_gen.rs:6641` / `6698-6714` — the equivalent handshake in
  `generate_spawn_expr_ir`
- `src/middle/core/ir_gen.rs:6543` / `6571-6572` / `6589-6593` / `6600` — `pending_env_*` and
  `closure_captures`
- `src/middle/core/ir_gen.rs:6284` / **`458`** — the two read points of `closure_captures`
- `src/middle/core/ir_gen.rs:510` / `1266` / `1399` — 3 other `ast::Type` construction sites

**Downstream**

- `src/middle/core/bytecode.rs:127-554` — `BytecodeInstr`, 66 variants
- `src/middle/core/bytecode.rs:558` / `649` — `opcode()` / `size()`
- `src/middle/core/bytecode.rs:943-2350` — `impl From<BytecodeFile> for BytecodeModule` (1,408
  lines)
- `src/middle/core/bytecode.rs:2312` / `2315` / `2341` — three hard-coded discards (compare `2344` /
  `2347`); old audit records, with review conclusions under “Tracking Hard-Coded Discarding” (two
  genuine losses + one false positive)
- `src/middle/core/bytecode.rs:2353` — `impl From<MonoType> for IrType` (bridge pending removal in
  [03](03-type-unification.md))
- `src/middle/passes/codegen/translator.rs:533` / `631` / `632` / `655-657` / `658-660` — 9 NOP
  degradations
- `src/middle/passes/codegen/operand.rs:36-45` / `72-77` — `OperandResolver`, with a `u8` upper
  limit of 255
- `src/backends/common/opcode.rs:120` — `opcode_name()`; 83 constants in the file
- `src/backends/interpreter/executor/ops/control.rs:90` — active implementation of
  `BytecodeInstr::Switch` (no corresponding IR variant)
- `src/backends/interpreter/executor/debug.rs:194` — dispatch match

**Current test state**

- `src/middle/core/ir_gen.rs` — 8,448 lines, 0 `#[cfg(test)]` blocks, 0 `mod tests` modules
- `src/middle/core/tests/mod.rs` — declares `bytecode` / `def_assign` / `local_slots`, with 29 tests
  in total; `def_assign` / `local_slots` positively pin DefId and slot naming, with no IR
  structural-invariant validation
- `src/middle/core/tests/bytecode.rs:421` / `423` / `1028` / `1173` — 4 references to ir_gen, all
  negative assertions
- `src/middle/core/tests/bytecode.rs:958-1209` — `test_every_opcode_roundtrips_not_silently_nop` (an
  example per-opcode round-trip criterion; the final test in the file, which has 1,209 lines / 23
  `#[test]` functions in total)

**Engineering configuration**

- `Cargo.toml:37-39` — dev-dependencies are only `criterion` / `proptest`; there is no regalloc /
  petgraph / graphlib in `[dependencies]`
- `docs/src/.vitepress/config.js:226-231` — the sidebar automatically scans `/rfc/draft`; this
  document is not in that directory and is referenced by RFC-039 and the index for this directory

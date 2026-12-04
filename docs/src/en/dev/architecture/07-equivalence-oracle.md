# Refactoring Equivalence Criteria

> **Companion design document.** This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance-criteria tiering, and execution-stage ordering are covered in the main RFC-039
> text; the role of each companion document is described in the [directory index](index.md).

## Positioning and Scope

This document defines the criteria for proving that behavior remains unchanged during refactoring.
The criteria are **tiered according to the category of the refactoring step**, because different
categories require different strengths of equivalence: a pure relocation requires byte-for-byte
identity, whereas SSA conversion necessarily changes the shape of the IR and can only be judged by
behavioral equivalence.

**This document is a prerequisite for all refactoring.** Without these criteria,
[SSA conversion](04-ssa.md) cannot be implemented safely.

This document **does not cover**: the stage contracts themselves (see `02`), the design for
converging type representations (see `03`), or the dead-code cleanup inventory (see `06`).

## Current State

### The most dangerous code is precisely the code with zero test coverage

`src/middle/core/ir_gen.rs` (8448 lines):

- The file contains **neither `#[cfg(test)]` nor `mod tests`**
- Among the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively pin
  down the sentinel behavior of DefId allocation and slot naming; all four assertions in
  `bytecode.rs` that mention ir_gen are **negative assertions** (“ir_gen does not construct a
  particular instruction”)
- In other words: **IR structural invariants (dominance, unique definitions, jump targets, and type
  consistency) currently have zero verification**—this is exactly what the first tier of criteria is
  intended to fill

This file also happens to contain three classes of defects that **produce no errors when they
fail**:

**Defect class 1: Register misalignment.** The file contains six manually written save/restore
statement pairs, separated by more than 70 lines:

| Save point            | Restore point | Containing function           |
| --------------------- | ------------- | ----------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`          |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`        |
| `2116`                | `2180`        | Intermediate curried function |
| `2224-2229`           | `2284-2288`   | Innermost curried function    |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`    |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`     |

The file itself states this contract at `ir_gen.rs:248-249`: “**It must be physically adjacent to
the save/restore point for `next_temp`; otherwise an inner function's names will bleed into the
outer function**.”

The consequence of missing one restore is: `next_temp` leaks, and temporary-value IDs skip numbers.
**The IR remains self-consistent, still passes every check, and still compiles; only the values are
wrong.** Ordinary assertion tests cannot catch this.

**Defect class 2: Misalignment caused by semantic reordering of `arg_regs`.** The 747-line
`generate_call_expr_ir` (`7269-8014`) contains six branches that share the same `Vec<Operand>` and
perform semantic rewrites:

| Line        | Reordering semantics                          |
| ----------- | --------------------------------------------- |
| `7395`      | Namespace call: named arguments are reordered |
| `7724`      | Struct construction: fields are reordered     |
| `7835-7848` | Function call: named arguments are reordered  |

Default-value registers are also appended in the middle. **A misalignment reports no error; it only
produces wrong values.**

This class of error is even more dangerous because it **may not be detected even by a “canonicalized
snapshot”**—if the snapshot tool normalizes temporary register numbers away, as is conventional,
then an error such as “the third argument should have used the fifth register” is **exactly
identical** in the snapshot.

**Defect class 3 (eliminated): Silent failure of a span-keyed cross-layer contract.** `ReleasePlan`
previously used `Span` as its key (produced by `layers/ownership.rs:31`), passed it through
`checker.rs:1440`, and ultimately matched it against `self.release_plan.get(&stmt.span)` in `ir_gen`
to emit `Instruction::Drop`; any discrepancy in how the two sides compute spans → **the Drop
instruction silently disappears, with no error**. `overload_resolutions` has the same form.
**2026-10-13 (RFC-039 D20 / WBS 4.5):** both contracts were changed to use `PlanId`
**structural-identity keys** (the sole consumption entry points `ReleasePlan::consume` /
`OverloadResolutions::get`, with lookup and accounting performed in the same call; a nonempty set
difference produces E-level `W1090`), reducing defects in this class to zero—the implemented form
and criteria are described in [02](02-stage-contract.md) §2, “Implementation Form of Cross-Layer
Contract Keys.”

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> whose key is the module-unqualified `"Type.method"`)—its risk profile differs
> (definition-order/duplicate-name mismatch rather than span mismatch), and SSA conversion does not
> address it (see Mechanism 3 in [04](04-ssa.md)). There are therefore **2** span-keyed contracts
> (`ReleasePlan` / `overload_resolutions`).

### Existing Test Assets

The good news is that the raw materials for the criteria are sufficient:

| Asset                               | Scale                                                                                                                                                             | Can be used for                                                                                              |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `tests/yaoxiang/**/*.yx`            | **293** corpus files, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All are single-file paths**—see the limitation below | End-to-end behavioral diffing (**single-file side only**)                                                    |
| `src/std/tests/*.yx`                | A collection                                                                                                                                                      | Standard-library behavioral diffing                                                                          |
| `tests/integration/`                | 18 modules / 5846 lines                                                                                                                                           | CLI end-to-end tests (of which the 27 tests in `multifile.rs` provide the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, round-tripping every opcode)                                 | Bytecode-layer round-tripping                                                                                |

> **⚠️ Structural limitation of corpus coverage (added 2026-10-03)**
>
> There are **no `yaoxiang.toml` files at all** under the `tests/` directory (measured: 0).
> Consequently, all 293 corpus files take the `standalone` branch of `util/diagnostic/mod.rs:565`
> `check_files_with_diagnostics` → `check_single_file` → **`Pipeline::run` (the single-file path)**.
>
> **Consequence:** the third tier of criteria can **only validate changes to the single-file path**.
> There is currently **no corpus coverage** for the multi-file side of [`02`](02-stage-contract.md)
> (`orchestrator`'s `check_project` / `compile_project` / `check_source_in_project` /
> `compile_embedded_module`) or for the multi-file behavior described in
> [`03`](03-type-unification.md) / [`04`](04-ssa.md).
>
> **A multi-file corpus layer must be established in P2**; otherwise, the largest refactoring
> stage—the “Unified Driver”—has no executable criteria. The 27 tests in
> `tests/integration/multifile.rs` are the only existing multi-file-side coverage, but they test
> semantic outcomes rather than compilation-stage contracts.

**However, these assets share a common defect**: they test “input → output,” not whether the
intermediate representation is correct. The IR layer currently has **absolutely no criteria**.

## Target Design

### Core Principle: Criteria Are Tiered by Refactoring Category

**This is the single most important rule in this document.** Using one criterion (usually “full
equality of the IR snapshot”) for every refactoring type is incorrect—some refactorings
**necessarily change the shape of the IR**.

| Refactoring category                                                                  | Criterion type                                                                              | Strength  | Documents involved                          |
| ------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- | --------- | ------------------------------------------- |
| **C1 Pure relocation** (splitting files, changing directories, extracting submodules) | IR canonicalized snapshot **zero-diff**                                                     | Strongest | `02`'s checker split, `04`'s lowering split |
| **C2 Orchestration change** (staging, unified Driver)                                 | Same **diagnostic set** for each entry point + same corpus behavior                         | Strong    | `02`                                        |
| **C3 Type-representation convergence**                                                | Same diagnostic codes and messages **(order may be canonicalized)**                         | Strong    | `03`                                        |
| **C4 IR-shape change** (SSA conversion)                                               | **Behavioral equivalence** (same execution results) + IR structural invariants              | Medium    | `04`                                        |
| **C5 Frontend paradigm change** (grammar-driven)                                      | Same AST snapshot + **identical diagnostic code+span for every diagnostic** + same behavior | Strong    | `05`                                        |
| **C6 Pure deletion**                                                                  | No equivalence criterion needed; only confirmation that there are no references             | —         | `06`                                        |

**The distinction between C1 and C4 is critical**: C1 requires byte-for-byte identical IR (any
change is a regression), whereas C4 acknowledges that the IR will change and instead requires “the
program behaves the same + the IR satisfies its invariants.”

> **⚠️ C5′ explicitly does not exist**
>
> Diagnostic requirements in the error-recovery dimension are **not relaxed**: the
> synchronization-point set of `ParserState::synchronize()` and the `Expr::Error` /
> `StmtKind::Error` placeholders jointly determine each diagnostic's code and span. When changes to
> the syntax surface or precedence table touch these contracts, they must remain identical item by
> item. Failure to do so is an implementation defect and **does not justify relaxing the criteria**.
>
> If testing reveals that a change cannot preserve the existing diagnostics, the correct action is
> to **report that finding accurately and reassess the proposal** (including “maintain the status
> quo”), **not to modify the criteria**.

### Three Tiers of Criteria

#### Tier 1: Static IR Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is much
stronger than snapshots because it checks **semantic invariants**, not a concrete shape.

| Invariant                                                                                | Defects it catches                                                                                                     | Typical cause                                                 |
| ---------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **Use-before-def dominance**                                                             | Every `Operand::Local(n)` read must have a definition path on the CFG that dominates the current point                 | Register misalignment, omitted restore                        |
| **Value-definition uniqueness** (only in SSA form)                                       | Every SSA value has exactly one definition point; joins must contain a `Phi`                                           | Incorrectness introduced by SSA conversion itself             |
| **Phi consistency**                                                                      | The number of `Phi` inputs == the number of corresponding predecessor basic blocks, and every input type is consistent | Missing predecessor, type mismatch                            |
| **Jump target exists**                                                                   | Every jump label exists in `blocks`                                                                                    | Translation error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global slot out of bounds**                                                            | `Operand::Global(i)` satisfies `i < globals.len()`                                                                     | Slot-allocation error                                         |
| **Type consistency**                                                                     | An instruction's `dst` and `src` have compatible `MonoType`s                                                           | Bridged type-representation error                             |
| **Inner-scope isolation** (corresponding to the explicit promise at `ir_gen.rs:248-249`) | Function A's `cur_locals` does not contain a temporary name belonging to function B                                    | The six save/restore contracts                                |

**The verifier must exist before SSA conversion** and must **first pass on the current (non-SSA)
IR**—otherwise, it cannot be used to prove equivalence before and after the transformation.

#### Tier 2: Canonicalized IR Snapshots (Cover C1/C3/C5)

IR snapshots must be **canonicalized**; otherwise, any change to register numbering will cause the
full diff to fail:

| Canonicalization item      | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| -------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Strip `Span`               | Set every span field to a sentinel value. **This only truly took effect starting with WBS 6.6.12**: previously, the `type_decl` line printed the `ast::Type` Debug text of the type-declaration carrier, and measurement showed that **100% of span leakage in IR snapshots came from that line** (96 lines / 69 files); after the carrier was replaced with an IR-native narrowed shape, spans no longer appear anywhere in the snapshot |
| Rename temporary values    | Rename them to `%0 %1 %2 ...` in order of first appearance, **preserving definition-use topological order**                                                                                                                                                                                                                                                                                                                               |
| Make global slots relative | Renumber them in order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                                              |
| Sort predecessors          | Sort `Phi` inputs by predecessor label (`successors` has not been included in snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                                             |
| Sort struct fields         | Sort only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                                              |

**The normalization tool's output must be checked into the repository**
(`src/middle/ir/tests/snapshots/`), explicitly updated whenever the IR definition changes, and
manually reviewed when updated.

**Known limitation (must be documented):** canonicalization erases information about “which register
the Nth argument used,” so **tier 2 alone is insufficient to cover defect class 2**. During C1, the
safety of `arg_regs` reordering must be guaranteed jointly by tier 1's dominance checks and corpus
behavioral diffing.

#### Tier 3: End-to-End Corpus Diffing (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` + `src/std/tests/*.yx` once before and once
after the change, and compare:

| Comparison target      | Normalization rule                                                                                                                              |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is not included in the comparison** (type-representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                                                |
| Runtime stdout/stderr  | Compare after sorting                                                                                                                           |
| `dump_bytecode` output | Compare only during C1/C2 (the bytecode may change with the IR)                                                                                 |

**Behavioral diffing in the C4 (SSA conversion) stage must cover**: all three ownership
transfers—ref/borrow/move—closure capture, currying (`generate_curry_*`), spawn and iterator for,
sum-type pattern matching, existential forcing points, `?` / Try propagation, method overloads
(`overload_resolutions` span keying), and Drop sequences for refinement constraints (`ReleasePlan`).

**Performance baseline:** corpus diffing guarantees “same behavior,” but not “same elapsed time.” In
P2, while establishing the differential baseline, use the `criterion` crate already present in
dev-dependencies to establish and check in 2–3 smoke benchmarks (total corpus compilation time /
interpretation throughput for typical programs / CLI cold-start time) as the performance criteria
for subsequent pipeline changes—removing slot reuse, expanding `Phi` into `Move` chains, and adding
Driver indirection layers can all change elapsed time; without a baseline, nothing will catch such
regressions.

### Dedicated Criteria for Correctness-Defect Fixes

The defect that [`02`](02-stage-contract.md) is intended to fix requires **dedicated criteria** and
must not be mixed into the three tiers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // For the same source containing x: Sorted(3), the diagnostic sets of the single-file and multi-file paths must be equal
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must be written first in a failing state** (red), to confirm that it catches the
existing defect, before the fix begins. If it unexpectedly passes, the defect analysis must be
reviewed again.

Similar criteria (accompanying [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                     | Defects it prevents                                                                                                                                         |
| ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_program_stage_coverage`        | Every `Program::stages()` ⊆ `Stage::ALL` and equals the expected array                                                                        | A stage omitted from the wiring in the future                                                                                                               |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                               | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                                               |
| `test_release_plan_spans_consumed`   | The `PlanId` set produced by ownership ⊆ the set consumed during IR construction (**settled by structural identity, with no allowlist**)      | Silent loss of Drops due to span-keyed `ReleasePlan` behavior (historical form; after key migration, the consumption ledger + `W1090` provide the fallback) |
| `test_overload_resolutions_consumed` | Per corpus file: produced overload resolutions ⊆ consumed resolutions, and the **evidence floor** is `examined ≥ 1` / actually consumed `≥ 2` | Resolution entries being silently discarded (leading to a silently incorrect answer through fallback to the default binding)                                |
| `test_obligations_drained`           | CI fails if any `Obligations` field has no consumption point anywhere in the repository                                                       | The entire class of these defects                                                                                                                           |

### Routing Criteria for Semantic Corrections (D59)

RFC-039's refactoring contract consists of **tiered equivalence (C1–C6) + a dedicated
semantic-correction channel** (P3 / P3.5 + decision registry): the constraints “C5′ does not exist”
and “no relaxation is permitted” govern the **strength of the criteria**, not the requirement to
preserve incorrect semantics. There is only one **decidable entry criterion** for routing:

> **Question: Is the old behavior consistent with the already-written specification?** (The
> criterion is whether an RFC/SPEC section number can be cited and a minimal counterexample
> supplied)

- **A section can be cited**: The old behavior violates a clause—it should have reported but did not
  / should have passed but did not / silently produced an incorrect result—and the counterexample is
  reproducible ⇒ **types A/B/C may be fixed alongside the refactoring**.
- **No section can be cited** (the specification is silent or ambiguous, or the old behavior was
  already compliant) ⇒ **types D/E/F require user adjudication first**.

**“Success” does not depend on whether the compiler accepts the program**: a program that the
compiler mistakenly accepts is not a success—the mistaken acceptance is itself the defect to be
fixed. Recording it as success amounts to protecting the defect with the rules.

**All five requirements for A/B/C are mandatory**:

1. **Red first, then green**—the red criterion must exist first and must genuinely fail currently
   (see the [HOWTO](../HOWTO.md) self-check). “Green, then red” does not count: without a red
   criterion, it is impossible afterward to distinguish a “fix” from a “regression.”
2. **Do not change the externally observable behavior of programs that previously complied with the
   specification**—a program that was previously compliant and could run correctly must not become a
   failure because of this change, and its existing diagnostics (code / message / exit code) must
   not change. It is **permitted** to make a path that previously violated the specification fail or
   become more conspicuous (no diagnostic → new W/E code or an increased severity)—that is the
   correction itself.
3. **Register it in the same commit**—the corresponding WBS row must identify the error type
   (A/B/C) + **correct the affected prose in place** (the prose describes only the current state;
   the before/after diff and red→green evidence are retained in the commit message/record) + the
   PR's required block must contain the “Error type” line.
4. **Regenerate the baseline in the same commit + manually review the diff** (IR snapshots / corpus
   diffs). The classification is **not** a reason to exempt this review.
5. **Clause + counterexample**—the commit message and the PR's “Error type” line must state the
   RFC/SPEC **section number** and the **minimal counterexample** for the behavior (a compilable
   source snippet or a command and its output); if this cannot be supplied ⇒ the change must not be
   treated as A/B/C and must fall back to D/E/F.

| Type                                                  | Criterion                                                                                       | Typical form                                                                                                                                                                                                               | Precedent                           |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| **A Silent failure**                                  | An error that should have been reported is swallowed                                            | Empty `Unproven` arm, silently missing solver, `unwrap_or_default` fallback                                                                                                                                                | 3.3 / 3.4.1 (W1063) / 3.4.2 (W1081) |
| **B Silent mismatch**                                 | Key mismatch / choosing between parallel representations / span-keyed misalignment              | Span key silently losing Drops, two representations of the same concept                                                                                                                                                    | 3.4.5 / D20 / D57                   |
| **C Undefined behavior and loss of resource control** | Crash, stack overflow, uninitialized slot, bytecode-version mismatch, silently incorrect result | Pathological generic recursion (compile-time stack overflow), two hard-coded `.42` discards (the third report is a false positive for a dead field), bare-name ambiguity randomly dispatched to an incorrect value (3.8.2) | 3.4.8 ①/② / D52                     |

**If no clause can be cited, or the old behavior was already compliant and the existing behavior is
to change → types D/E/F still require user adjudication first** (see “When requesting user
adjudication (mandatory)” in the repository-root `AGENTS.md`):

| Type                         | Criterion                                                                                                               | Examples                  |
| ---------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| **D User-visible semantics** | Externally visible additions/removals/changes to diagnostic codes, external error text, module semantics, or exit codes | D54 / D55 / RFC-029g      |
| **E Public contract tables** | The error-code table, opcode table, type table, or entry-stage table itself                                             | D1 / D6 / D12 / D20 / D23 |
| **F RFC design change**      | Meta-type universe, new E codes, wholesale removal of syntax                                                            | D53 / RFC-033 / RFC-029g  |

**Silence in the specification ≠ violation of the specification**: whenever the specification is
silent or ambiguous, the change must fall back to D/E/F—“I think this is more correct” is not an
entry criterion.

**Primary-error attribution:** a change is classified by its **primary error type**; incidental
behavior changes within the minimal patch set for the same root cause may be listed separately on
the PR's “D3 patch determination” line (precedent: 3.4.8 ① has primary error type C, with three
incidental type-A asymmetric defects).

**Relationship to C1/C2:** changes of type A/B/C **must not** be declared C1 (byte-for-byte
invariance) or C2 (identical diagnostic set)—the definitions of those two categories are precisely
behavioral invariance; an incidental fix must instead be declared under the corresponding category
among C3/C4/C6.

**Why not use a topic-based allowlist:** [08](08-maintenance-mechanism.md) already states that “the
exemption count itself enters the gate report,” and such a list will grow; cases involving a
“primary type + incidental fix” will inevitably fall on the boundary. The entry criterion is Boolean
and decidable.

### Regression Gates

Add the following CI checks (following the existing conventions in `scripts/ci/`):

| Check                                           | Trigger                                                                   | Failure condition                                                                                                                                                       |
| ----------------------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`                       | Changes of type C1/C3/C5                                                  | Snapshot files have a diff, but the commit message does not contain the `snapshot-update` marker                                                                        |
| ~~`check-ir-verifier.sh`~~ (retired 2026-12-02) | All IR changes                                                            | The criterion is now covered by the test suite's `test_verify_loose_corpus_green` (executed by `cargo test --lib`); the script was retired to avoid duplicate execution |
| `check-corpus-parity.py`                        | Changes of type C2/C4/C5                                                  | The corpus diff is nonempty                                                                                                                                             |
| ~~`check-stage-contract.py`~~ (not to be built) | All                                                                       | The criterion is covered by the Rust test in `src/driver/tests/stage.rs`; no separate script is provided                                                                |
| `check-perf-regression.sh`                      | Changes touching the compilation pipeline or execution path (P4/P6/P7/P8) | Performance-baseline regression >10% and the PR contains no explanation                                                                                                 |

### Binding to the Companion Documents

| Document                                                                       | Must have first                                                           | Criterion strength             |
| ------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | ------------------------------ |
| [02-stage-contract.md](02-stage-contract.md) (staging)                         | This document's defect criterion (red first)                              | C2: identical diagnostic set   |
| [03-type-unification.md](03-type-unification.md) (type representation)         | Tier 1 verifier's type-consistency invariant                              | C3: identical diagnostic codes |
| [04-ssa.md](04-ssa.md) (SSA conversion)                                        | **All three tiers**, and the verifier must first pass on the non-SSA form | C4: behavioral equivalence     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (frontend generatorization) | AST snapshot + diagnostic criteria                                        | C5: use all three              |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)             | Reference scan                                                            | None                           |

## Key Decisions and Rationale

**Tiered rather than a single criterion.** Using “full equality of the IR snapshot” as the criterion
for SSA conversion (C4) would fail immediately, inducing the team to relax the criterion; tiering
ensures that each step uses the strength it can bear. At the same time, the tier 1 verifier covers
dominance checks, turning “errors that cannot be tested” into “invariants that can be
tested”—something snapshots cannot do. The criteria assets are checked into the repository and
evolve with the code; they are not a one-time investment.

### Rejected Approaches

- **Using only end-to-end corpus diffing**—defect classes 1/2/3 are precisely those in which “the
  program still ran in some fashion”; end-to-end diffing is insensitive to them. SSA conversion is
  especially dangerous: skipped register numbers may affect only performance rather than output,
  while a span mismatch that causes Drops to be lost **becomes visible only for particular inputs**,
  and the corpus may not cover them.
- **Using only IR snapshots**—snapshots are inherently immune to defect class 2 (see the
  “Canonicalization” section), and they fail completely in the C4 stage.
- **Using only property-based testing** (`proptest` is already a dependency)—random programs have
  difficulty covering ownership, existential, and refinement paths that require particular shapes to
  trigger. **However, it can serve as a supplement**: for the first class (simple
  expressions/arithmetic), it is indeed better than a fixed corpus, and it is recommended for
  introduction as a supplementary C4 criterion after corpus diffing is stable.
- **Refactoring first and adding tests afterward**—this project has already encountered that
  pitfall. The 8 orphaned test trees recorded in
  [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1005 lines / 78 tests that have never run)
  are products of “creating the directory first, then failing to wire it up.” The criteria must
  precede the refactoring.

## Known Limitations and Risks

- **Tier 1's verifier requires pre-SSA lookahead information.** In non-SSA form, the concept of a
  “unique definition point” does not exist (`Operand::Local(n)` refers to a slot that may be written
  multiple times). The verifier therefore needs two modes: `verify_ssa` (strict, including Phi
  checks) and `verify_loose` (only dominance and type checks, allowing multiple definitions).
  **`verify_loose` must first pass on the existing IR**; this is the single largest engineering task
  in the design.
- **Tier 2's canonicalization misses defect class 2.** This is a known limitation and can only be
  addressed jointly by tier 1 and tier 3; it cannot be solved by strengthening canonicalization.
- **Tier 3's corpus diffing is sensitive to nondeterministic output.** If a `.yx` corpus file
  produces output that depends on hash iteration order or time, the diff will fail spuriously. Such
  corpus files must be filtered out when establishing the baseline.
- **Checking snapshots into the repository creates a maintenance cost.** Whenever the IR definition
  changes, snapshots must be explicitly updated, requiring review discipline.
- **The corpus covers only the single-file path.** There is no `yaoxiang.toml` under `tests/`, so
  all 293 corpus files take the single-file path—see the limitation described under “Existing Test
  Assets.”

> **All open questions originally listed in this section have been adjudicated.** The item-by-item
> decisions are recorded in
> [RFC-039 Decision Registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D64). **This
> document contains no remaining pending items.**

## See Also

- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — overarching master plan
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, this
  repository's existing example of an “item-by-item round-trip” criterion
- `src/middle/core/tests/bytecode.rs:769-814` — sentinel test that uses `include_str!` to read
  source code for static differential comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — bidirectional set-difference assertions + snapshot
  table, requiring updates whenever a new frontend is integrated
- `ir_gen.rs:248-249` — explicit statement of the save/restore physical-adjacency contract

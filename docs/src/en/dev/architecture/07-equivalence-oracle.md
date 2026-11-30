# Refactoring Equivalence Criteria

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, tiering of acceptance criteria, and execution phase order are covered in the
> main RFC-039 document; the role of each companion document is described in the
> [index for this directory](index.md).

## Positioning and Scope

This document defines the criteria for “how to prove that behavior remains unchanged” during
refactoring. The criteria are **tiered according to the category of the refactoring step**, because
different categories require different strengths of equivalence: a pure move requires byte-for-byte
identity, whereas SSA conversion inevitably changes the shape of the IR and can only be judged
behaviorally equivalent.

**This document is a prerequisite for all refactoring.** Without criteria,
[SSA conversion](04-ssa.md) cannot be implemented safely.

This document **does not cover**: the phase contracts themselves (see `02`), the design for
converging type representations (see `03`), or the dead-code cleanup inventory (see `06`).

## Current State

### The riskiest code today is precisely the code with zero test coverage

`src/middle/core/ir_gen.rs` (8,448 lines):

- The file contains **no `#[cfg(test)]` and no `mod tests`**.
- Of the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively pin the
  sentinel behavior of DefId allocation and slot naming; all four assertions in `bytecode.rs` that
  mention `ir_gen` are **negative assertions** (“`ir_gen` does not construct a particular
  instruction”).
- In other words, **IR structural invariants (dominance, unique definitions, jump targets, and type
  consistency) currently have zero validation**—which is exactly the gap that the first tier of
  criteria is intended to fill.

This file also happens to contain three classes of defects that **produce no errors when they
fail**:

**Defect class 1: register misalignment.** The file contains six manually paired save/restore
statements, separated from their counterparts by more than 70 lines:

| Save point            | Restore point | Containing function           |
| --------------------- | ------------- | ----------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`          |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`        |
| `2116`                | `2180`        | Curried intermediate function |
| `2224-2229`           | `2284-2288`   | Curried innermost function    |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`    |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`     |

The file itself states this contract at `ir_gen.rs:248-249`: “**The save/restore point for
`next_temp` must be physically adjacent**, or names from the inner function will bleed into the
outer function.”

The consequence of missing a restore is: `next_temp` leaks and temporary values skip numbers. **The
IR remains self-consistent, still passes every check, and still compiles; only the values are
wrong.** Ordinary assertion tests cannot catch this.

**Defect class 2: semantic reorder misalignment in `arg_regs`.** `generate_call_expr_ir`
(`7269-8014`, 747 lines) has six branches that share the same `Vec<Operand>` and perform semantic
rewrites:

| Line        | Reordering semantics                      |
| ----------- | ----------------------------------------- |
| `7395`      | Namespace call: named-argument reordering |
| `7724`      | Struct construction: field reordering     |
| `7835-7848` | Function call: named-argument reordering  |

Default-value registers are also appended along the way. **A misalignment produces no error; it only
produces incorrect values.**

This class of error is even more dangerous because it **may also go undetected under a “normalized
snapshot”**—if the snapshot tool normalizes temporary register numbers away, as is customary, then
an error such as “the third argument should have used the fifth register” appears **exactly the
same** in the snapshot.

**Defect class 3 (eliminated): silent failure of a span-keyed cross-layer contract.** `ReleasePlan`
formerly used `Span` as its key (produced at `layers/ownership.rs:31`), passed it through
`checker.rs:1440`, and finally matched it via `self.release_plan.get(&stmt.span)` in `ir_gen` before
emitting `Instruction::Drop`; if the two sides compute spans differently in any way, the **Drop
instruction silently disappears, with no error**. `overload_resolutions` has the same shape. **On
2026-10-13 (RFC-039 D20 / WBS 4.5)**: both contracts were changed to use a `PlanId` **structural
identity key** (the sole consumption entry points `ReleasePlan::consume` /
`OverloadResolutions::get`; retrieval and accounting occur in the same call; a non-empty difference
is E-level `W1090`), reducing this class of defects to zero—the implemented form and criteria are
described in [02](02-stage-contract.md) §2, “Implemented Form of Cross-Layer Contract Keys.”

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> whose key is the module-unqualified `"Type.method"`)—and its risk profile is different
> (definition-order/name-collision mismatch rather than span mismatch), and SSA conversion does not
> resolve it (see [04](04-ssa.md), Mechanism Three for its disposition). Therefore, there are **2**
> span-keyed contracts (`ReleasePlan` / `overload_resolutions`).### Existing Test Assets

The good news is that the raw material for these criteria is substantial:

| Asset                               | Scale                                                                                                                                                             | Can be used for                                                                                             |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `tests/yaoxiang/**/*.yx`            | **293** corpus files, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All are single-file paths**—see the limitation below | End-to-end behavior diffing (**single-file side only**)                                                     |
| `src/std/tests/*.yx`                | A batch of files                                                                                                                                                  | Standard-library behavior diffing                                                                           |
| `tests/integration/`                | 18 modules / 5,846 lines                                                                                                                                          | CLI end-to-end testing (of these, the 27 tests in `multifile.rs` are the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1,131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, round-tripping each opcode)                                 | Bytecode-level round trips                                                                                  |

> **⚠️ Structural limitation of corpus coverage (added on 2026-10-03)**
>
> There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (measured count: 0).
> Consequently, all 293 corpus files take the `standalone` branch of `util/diagnostic/mod.rs:565`
> `check_files_with_diagnostics` → `check_single_file` → **`Pipeline::run` (single-file path)**.
>
> **Consequence**: the third tier of criteria can **only validate changes to the single-file path**.
> There is currently **no corpus coverage** for the multi-file side of [`02`](02-stage-contract.md)
> (`orchestrator`’s `check_project` / `compile_project` / `check_source_in_project` /
> `compile_embedded_module`) or for the multi-file behavior of [`03`](03-type-unification.md) /
> [`04`](04-ssa.md).
>
> **A multi-file corpus layer must be established in P2**, or the largest refactoring phase—the
> “Unified Driver”—will have no executable criterion. The 27 tests in
> `tests/integration/multifile.rs` are the only existing multi-file-side coverage, but they test
> semantic results rather than compilation-phase contracts.

**However, these assets share a common defect**: they test “input → output,” not “whether the
intermediate representation is correct.” The IR layer currently has **no criterion whatsoever**.

## Target Design

### Core Principle: Criteria Are Tiered by Refactoring Category

**This is the single most important point in this document.** Using a single criterion—usually “full
equality of the IR snapshot”—for every kind of refactoring is incorrect, because some refactorings
**necessarily change the shape of the IR**.

| Refactoring category                                                            | Criterion type                                                                         | Strength  | Relevant documents                                    |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------- | --------- | ----------------------------------------------------- |
| **C1 Pure move** (splitting files, changing directories, extracting submodules) | IR normalized snapshot **zero-diff**                                                   | Strongest | The checker split in `02`; the lowering split in `04` |
| **C2 Orchestration change** (phasing, unified Driver)                           | **Same diagnostic set** at each entry point + same corpus behavior                     | Strong    | `02`                                                  |
| **C3 Type representation convergence**                                          | **Same** diagnostic codes and messages (order may be normalized)                       | Strong    | `03`                                                  |
| **C4 IR shape change** (SSA conversion)                                         | **Behavioral equivalence** (same execution results) + IR structural invariants         | Medium    | `04`                                                  |
| **C5 Frontend paradigm change** (grammar-driven)                                | Same AST snapshot + **identical diagnostic code+span for every entry** + same behavior | Strong    | `05`                                                  |
| **C6 Pure deletion**                                                            | No equivalence criterion required; only confirm that there are no references           | —         | `06`                                                  |

**The distinction between C1 and C4 is critical**: C1 requires byte-for-byte identical IR (any
change is a regression); C4 acknowledges that the IR will change and instead requires “same program
behavior + IR satisfies the invariants.”

> **⚠️ C5′ explicitly does not exist**
>
> The diagnostic requirements in the error-recovery dimension are **not relaxed**: the set of
> synchronization points in `ParserState::synchronize()` and the `Expr::Error` / `StmtKind::Error`
> placeholders jointly determine the code and span of diagnostics; when changes to the syntax
> surface or precedence table touch these contracts, every entry must remain identical. Failure to
> do so is an implementation defect and **does not constitute a reason to relax the criteria**.
>
> If testing reveals that the existing diagnostics cannot be preserved, the correct action is to
> **report that finding faithfully and reassess the design** (including “maintain the status quo”),
> **not to modify the criteria**.

### Three Tiers of Criteria

#### Tier 1: IR Static Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is much
stronger than snapshots because it checks **semantic invariants**, not a concrete shape.

| Invariant                                                                          | Defects caught                                                                                                              | Typical cause                                                 |
| ---------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **Use-before-def dominance**                                                       | Every `Operand::Local(n)` that is read must have a definition path in the CFG that dominates the current point              | Register misalignment, missed restore                         |
| **Uniqueness of value definitions** (only in SSA form)                             | Every SSA value must have exactly one definition point; a `Phi` must exist at joins                                         | Correctness of SSA conversion itself                          |
| **Phi consistency**                                                                | The number of `Phi` inputs must equal the number of corresponding predecessor basic blocks, and every input type must agree | Missing predecessor, type mismatch                            |
| **Jump target exists**                                                             | Every jump label must exist in `blocks`                                                                                     | Translation error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global slot out of bounds**                                                      | `Operand::Global(i)` must satisfy `i < globals.len()`                                                                       | Slot allocation error                                         |
| **Type consistency**                                                               | The `MonoType` of an instruction’s `dst` and `src` must be compatible                                                       | Bridged type representation error                             |
| **Inner isolation** (corresponding to the explicit promise at `ir_gen.rs:248-249`) | Function A’s `cur_locals` must not contain a temporary name from function B                                                 | The six save/restore contracts                                |

**The verifier must exist before SSA conversion**, and it must **first pass on the current, non-SSA
IR**—otherwise it cannot be used to prove equivalence before and after the transformation.

#### Tier 2: Normalized IR Snapshots (Covers C1/C3/C5)

IR snapshots **must be normalized**; otherwise any change in register numbering will cause the full
diff to fail:

| Normalization item      | Rule                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ----------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Strip `Span`            | Set every span field to a sentinel value. **This only became true with WBS 6.6.12**: previously, the `type_decl` line printed the Debug text of the type declaration carrier’s `ast::Type`; measurement showed that **100% of span leakage in IR snapshots came from that line** (96 lines / 69 files). After the carrier was replaced with an IR-native narrowed shape, spans no longer appear anywhere in snapshots. |
| Rename temporary values | Rename them to `%0 %1 %2 ...` in order of first appearance, **preserving the definition-use topological order**                                                                                                                                                                                                                                                                                                        |
| Relativize global slots | Renumber them in order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                           |
| Sort predecessors       | Sort `Phi` inputs by predecessor label (`successors` has not been included in snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                          |
| Sort struct fields      | Sort only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                           |

**The normalization tool’s output must be checked into the repository**
(`src/middle/ir/tests/snapshots/`), explicitly updated whenever the IR definitions change, and
manually reviewed as a diff when updated.

**Known limitation (must be stated)**: normalization erases the information about “which register
the Nth argument used,” so **Tier 2 alone is insufficient to cover defect class 2**. During C1, the
safety of `arg_regs` reordering must rely jointly on Tier 1’s dominance checks and corpus behavior
diffing.

#### Tier 3: End-to-End Corpus Diffing (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx` once before and once
after the change, and compare:

| Comparison target      | Normalization rule                                                                                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is not part of the comparison** (type representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                                            |
| Runtime stdout/stderr  | Compare after sorting                                                                                                                       |
| `dump_bytecode` output | Compare only during the C1/C2 stages (bytecode may change with the IR)                                                                      |

**The behavior diff for C4 (SSA conversion) must cover**: all three ownership
transfers—ref/borrow/move; closure captures; currying (`generate_curry_*`); spawn and iterator-based
`for` loops; sum-type pattern matching; existential coercion points; `?` / Try propagation; method
overloads (`overload_resolutions` span keying); and Drop sequences for refinement constraints
(`ReleasePlan`).

**Performance baseline**: corpus diffing guarantees “same behavior,” not “same elapsed time.” While
establishing the diff baseline in P2, use `criterion`, which is already present in dev-dependencies,
to establish and check in 2–3 smoke benchmarks (compile time for the full corpus / interpretation
throughput for typical programs / CLI cold-start time), providing a performance criterion for
subsequent pipeline changes. Removing slot reuse, expanding `Phi` into a chain of Moves, or adding
Driver indirection may all affect elapsed time; without a baseline, no one will intercept the
regression.

### Dedicated Criterion for Correctness-Loophole Fixes

The loophole that [`02`](02-stage-contract.md) is intended to fix requires an **independent
criterion** and must not be mixed into the three tiers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // The diagnostic sets of the single-file and multi-file paths must be equal for the same source containing x: Sorted(3)
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must first be written to fail** (red), confirming that it catches the existing loophole,
before the fix begins. If it unexpectedly passes, the loophole analysis must be reviewed again.

Similar criteria (companion to [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                            | Defect intercepted                                                                                                                               |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_program_stage_coverage`        | Every `Program::stages()` ⊆ `Stage::ALL` and the result equals the expected array                                                                    | A stage not wired in in the future                                                                                                               |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                                      | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                                    |
| `test_release_plan_spans_consumed`   | The set of `PlanId`s produced by ownership ⊆ the set consumed during IR construction (**settled by structural identity, with no allowlist**)         | `ReleasePlan` span keys silently dropping Drop (historical form; after the key migration, the consumption ledger + `W1090` provide the backstop) |
| `test_overload_resolutions_consumed` | File by file across the corpus: overload-resolution output ⊆ consumed output, and the **evidence floor** is `examined ≥ 1` / actually consumed `≥ 2` | Resolution entries being silently discarded (a silent wrong answer caused by falling back to the default binding)                                |
| `test_obligations_drained`           | CI fails if any `Obligations` field has no consumption point anywhere in the repository                                                              | This entire class of defects                                                                                                                     |

### Routing Criteria for Semantic Corrections (D59)

RFC-039’s refactoring contract consists of **graded equivalence (C1–C6) + a dedicated
semantic-correction channel** (P3 / P3.5 + decision registry): the constraints “there is no C5′” and
“there is no relaxation” govern the **strength of the criteria**, not the requirement that incorrect
semantics must be preserved verbatim. There is only one **decidable entry criterion**:

> **Question: Is the old behavior consistent with the written specification?** (The criterion is
> whether an RFC/SPEC section can be identified and a minimal counterexample provided.)

- **A section can be identified**: The old behavior violates a clause—it should have reported an
  error but did not, should have passed but did not, or silently returned an incorrect result—and
  the counterexample is reproducible ⇒ **classes A/B/C may be fixed alongside the refactoring**.
- **No section can be identified** (the specification is silent or ambiguous, or the old behavior
  was already compliant) ⇒ **classes D/E/F require prior user adjudication**.

**“Success” is not determined by whether the compiler accepts the program**: a program that the
compiler incorrectly accepts does not count as success—the incorrect acceptance is itself the defect
to be fixed; recording it as success means allowing the rules to protect a defect.

**All five A/B/C requirements are indispensable**:

1. **Red before green**—the red criterion must already exist and must currently fail for the right
   reason ([HOWTO](../HOWTO.md) self-check item). “Green then red” does not qualify: without a red
   criterion, it is impossible afterward to distinguish a “fix” from a regression.
2. **Do not change the externally observable behavior of programs that originally complied with the
   specification**—a program that was already compliant and ran correctly must not become a failure
   because of this change, and its existing diagnostics (code / text / exit code) must not change.
   It is **permitted** to make a path that originally violated the specification fail or become more
   conspicuous (no diagnostic → new W/E code, or an increase in severity)—that is the correction
   itself.
3. **Register it in the same commit**—the corresponding WBS row must indicate the error type
   (A/B/C) + **correct the affected main text in place** (the main text describes only the current
   state; the before/after diff and red→green evidence are retained in the commit message/record) +
   the PR’s required “Error type” line.
4. **Regenerate the baseline in the same commit + manually review the diff** (IR snapshots / corpus
   diff). Classification is **not** grounds for exempting this review.
5. **Clause + counterexample**—the commit message and the PR’s “Error type” line must state the
   **section number** in the RFC/SPEC and a **minimal counterexample** for the behavior (a
   compilable source segment or a command and its output). If this cannot be provided ⇒ the change
   must not be handled as A/B/C and must fall back to D/E/F.

| Class                                                 | Criterion                                                                                       | Typical form                                                                                                                                                                                                        | Precedent                               |
| ----------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------- |
| **A Silent failure**                                  | An error that should have been reported is swallowed                                            | Empty `Unproven` arm, a silently missing solver, `unwrap_or_default` fallback                                                                                                                                       | 3.3 / 3.4.1 (`W1063`) / 3.4.2 (`W1081`) |
| **B Silent mismatch**                                 | Key mismatch / choosing one of two parallel representations / span-keyed misalignment           | Span key silently dropping Drop; two representations of the same concept                                                                                                                                            | 3.4.5 / D20 / D57                       |
| **C Undefined behavior and loss of resource control** | Crash, stack overflow, uninitialized slot, bytecode version mismatch, silently incorrect result | Pathological generic recursion (compile-time stack overflow), two hardcoded discard sites for `.42` (the third is a false report on a dead field), bare-name ambiguity randomly assigned to the wrong value (3.8.2) | 3.4.8 ①/② / D52                         |

**If no clause can be identified, or the old behavior was already compliant and the existing
behavior is to change → classes D/E/F still require prior user adjudication** (see “Requesting User
Adjudication (Mandatory)” in the repository-root `AGENTS.md`):

| Class                          | Criterion                                                                                                                                | Examples                  |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| **D User-visible semantics**   | The externally visible surface of diagnostic code additions/removals/changes, externally visible error text, module semantics, exit code | D54 / D55 / RFC-029g      |
| **E External contract tables** | The error code table, opcode table, type table, or entry-stage table itself                                                              | D1 / D6 / D12 / D20 / D23 |
| **F RFC design change**        | Metatype universe, new E codes, wholesale removal of syntax                                                                              | D53 / RFC-033 / RFC-029g  |

**An unspecified matter does not imply a specification violation**: whenever the specification is
silent or ambiguous, the change must fall back to D/E/F—“I think this is more correct” is not an
entry criterion.

**Primary-error attribution**: A change is classified by its **primary error type**; incidental
behavior changes within the minimal change set for the same root cause may be listed separately on
the PR’s “D3 patch determination” line (precedent: 3.4.8 ① has primary error class C, with three
asymmetric class A defects incidentally fixed).

**Relationship to C1/C2**: A/B/C changes **must not** be declared C1 (byte-for-byte invariance) or
C2 (same diagnostic set), because the definitions of those classes require unchanged behavior. An
opportunistic fix must instead be declared as the corresponding category among C3/C4/C6.

**Why not use a thematic allowlist**: [08](08-maintenance-mechanism.md) already declares that “the
exemption count itself enters the gate report”; lists inevitably expand, and cases involving “one
primary error plus incidental fixes” inevitably fall on the boundary. The entry criterion is
Boolean-decidable.

### Regression Gates

Add the following CI checks (structurally aligned with the existing conventions in `scripts/ci/`):

| Check                      | Trigger                                                                   | Failure condition                                                                           |
| -------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`  | C1/C3/C5 changes                                                          | Snapshot files differ, but the commit message does not contain the `snapshot-update` marker |
| `check-ir-verifier.sh`     | All IR changes                                                            | `verify()` reports an error for any corpus case                                             |
| `check-corpus-parity.py`   | C2/C4/C5 changes                                                          | The corpus diff is non-empty                                                                |
| `check-stage-contract.py`  | All changes                                                               | `Program::stages()` does not match `Stage::ALL`                                             |
| `check-perf-regression.sh` | Changes touching the compilation pipeline or execution path (P4/P6/P7/P8) | The performance baseline regresses by >10%, and the PR provides no explanation              |

### Binding to Companion Documents

| Document                                                                       | Must exist first                                                      | Criterion strength         |
| ------------------------------------------------------------------------------ | --------------------------------------------------------------------- | -------------------------- |
| [02-stage-contract.md](02-stage-contract.md) (phasing)                         | The loophole criterion from this document (red first)                 | C2: same diagnostic set    |
| [03-type-unification.md](03-type-unification.md) (type representation)         | Tier 1’s type-consistency invariant                                   | C3: same diagnostic codes  |
| [04-ssa.md](04-ssa.md) (SSA conversion)                                        | **All three tiers**, and the verifier must first pass on non-SSA form | C4: behavioral equivalence |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (frontend generatorization) | AST snapshots + diagnostic criteria                                   | C5: use all three          |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)             | Reference scanning                                                    | None                       |

## Key Decisions and Rationale

**Grading rather than a single criterion.** Using “full equality of the IR snapshot” as the
criterion for SSA conversion (C4) would fail outright, tempting the team to weaken the criteria;
grading ensures that each step uses the strength it can bear. At the same time, Tier 1’s verifier
covers dominance checks and turns “errors that cannot be tested” into “invariants that can be
tested”—something snapshots cannot do. The criterion assets are checked into the repository and
evolve with the code; they are not a one-time investment.

### Rejected Directions

- **Using only end-to-end corpus diffing**—defect classes 1/2/3 are precisely those in which “the
  program still runs in some way”; end-to-end diffing is insensitive to them. SSA conversion is
  especially dangerous: a skipped register number may affect only performance rather than output,
  while a Drop lost through a span mismatch **appears only for specific inputs**, and the corpus may
  not cover them.
- **Using only IR snapshots**—snapshots are inherently immune to defect class 2 (see the
  “Normalization” section), and they fail completely during C4.
- **Using only property-based testing** (`proptest` is already a dependency)—random programs have
  difficulty covering ownership, existential, and refinement paths that require specific shapes to
  be triggered. **However, it can serve as a supplement**: it does provide better coverage than a
  fixed corpus for the first category (simple expressions/arithmetic), and it is recommended for
  introduction as a supplementary C4 criterion after corpus diffing has stabilized.
- **Refactoring first and adding tests later**—this project has already encountered that trap. The 8
  orphan test trees recorded in [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1,005 lines /
  78 tests that have never run) are the product of “creating the directory first and then failing to
  wire it up.” Criteria must precede refactoring.

## Known Limitations and Risks

- **Tier 1 requires SSA lookahead information.** In non-SSA form, the concept of a “unique
  definition point” does not exist (`Operand::Local(n)` points to a slot that may be written
  multiple times). The verifier therefore needs two modes: `verify_ssa` (strict, including Phi
  checks) and `verify_loose` (dominance and types only, allowing multiple definitions).
  **`verify_loose` must first pass on the existing IR**; this is the largest single workload in the
  design.
- **Tier 2 misses defect class 2.** This is a known limitation and can only be covered jointly by
  Tier 1 and Tier 3; strengthening normalization cannot solve it.
- **Tier 3’s corpus diffing is sensitive to nondeterministic output.** If any `.yx` corpus file
  produces output that depends on hash iteration order or time, the diff will fail spuriously. Such
  files must be identified while establishing the baseline.
- **Checking snapshots into the repository creates maintenance overhead.** Whenever the IR
  definitions change, the snapshots must be explicitly updated, which requires review discipline.
- **The corpus covers only the single-file path.** There is no `yaoxiang.toml` under `tests/`, and
  all 293 corpus files take the single-file path—see the limitation under “Existing Test Assets.”

> **All open questions originally listed in this section have been adjudicated.** The individual
> decisions are recorded in the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50). **No
> pending items remain in this document.**

## See Also

- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — overarching master plan
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, the
  repository’s existing exemplar of an “item-by-item round-trip” criterion
- `src/middle/core/tests/bytecode.rs:769-814` — sentinel test that uses `include_str!` to read
  source code for static paired comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — bidirectional set-difference assertions + snapshot
  table, forcing an update whenever a new frontend is integrated
- `ir_gen.rs:248-249` — explicit declaration of the physical-adjacency contract for save/restore
  points

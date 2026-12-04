# Refactoring Equivalence Criteria

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, tiering of acceptance criteria, and execution-phase order are specified in the main RFC-039
> text; for the positioning of each companion document, see the
> [index for this directory](index.md).

## Positioning and Scope

This document defines the criteria for determining “how to prove that behavior remains unchanged”
during refactoring. The criteria are **tiered by refactoring-step category**, because each category
requires a different degree of equivalence: a pure relocation requires byte-for-byte identity,
whereas SSA conversion necessarily changes the shape of the IR and can only be judged behaviorally
equivalent.

**This document is a prerequisite for all refactoring.** Without criteria,
[SSA conversion](04-ssa.md) cannot be implemented safely.

This document **does not cover** the stage contracts themselves (see `02`), the design for
type-representation convergence (see `03`), or the dead-code cleanup inventory (see `06`).

## Current State

### The Most Dangerous Code Is Precisely the Code with Zero Test Coverage

`src/middle/core/ir_gen.rs` (8,448 lines):

- The file contains **no `#[cfg(test)]` and no `mod tests`**
- Among the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively pin
  down the sentinel behavior of DefId allocation and slot naming; all four assertions in
  `bytecode.rs` that mention ir_gen are **negative assertions** (“ir_gen does not construct a
  particular instruction”)
- In other words: **IR structural invariants (dominance, unique definitions, jump targets, and type
  consistency) currently have no validation at all**—and this is precisely the gap that the first
  layer of criteria is intended to fill

This file also happens to contain three classes of defects **that produce no errors when they
fail**:

**Defect Class 1: Register Misalignment.** The file contains six manually written pairs of
save/restore statements, separated by more than 70 lines:

| Save Point            | Restore Point | Containing Function         |
| --------------------- | ------------- | --------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`        |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`      |
| `2116`                | `2180`        | Intermediate curry function |
| `2224-2229`           | `2284-2288`   | Innermost curry function    |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`  |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`   |

The file itself states this contract at `ir_gen.rs:248-249`: “**It must be physically adjacent to
the `next_temp` save/restore point; otherwise names in the inner function will bleed into the outer
function**”.

Omitting even one restore causes `next_temp` to leak and temporary-value numbering to skip values.
**The IR remains self-consistent, still passes every check, and still compiles; it merely computes
the wrong values.** Ordinary assertion tests cannot catch this.

**Defect Class 2: Misalignment in the Semantic Reordering of `arg_regs`.** The six branches inside
`generate_call_expr_ir` (`7269-8014`, 747 lines) share the same `Vec<Operand>` and perform semantic
rewrites:

| Line        | Reordering Semantics                      |
| ----------- | ----------------------------------------- |
| `7395`      | Namespace call: named-argument reordering |
| `7724`      | Struct construction: field reordering     |
| `7835-7848` | Function call: named-argument reordering  |

Default-value registers are also appended along the way. **A misalignment reports no error; it only
produces wrong values.**

This class is even more dangerous because it **may not be detected even under a normalized
snapshot**. If the snapshot tool normalizes temporary register numbers away—as is standard
practice—then an error such as “the third argument should have used the fifth register” is
**completely identical** in the snapshot.

**Defect Class 3 (Eliminated): Silent Failure of a Span-Keyed Cross-Layer Contract.** `ReleasePlan`
once used `Span` as its key (produced in `layers/ownership.rs:31`, passed through `checker.rs:1440`,
and ultimately matched by `self.release_plan.get(&stmt.span)` in `ir_gen` to emit
`Instruction::Drop`). If the two sides computed spans differently in any respect → **the Drop
instruction silently disappears, with no error**. `overload_resolutions` has the same shape.
**2026-10-13 (RFC-039 D20 / WBS 4.5)**: Both contracts were changed to use `PlanId`
**structural-identity keys** (with the sole consumption entry points `ReleasePlan::consume` /
`OverloadResolutions::get`, where reading and accounting occur in the same invocation; a non-empty
difference produces a Grade E `W1090`), reducing this defect class to zero—the implementation form
and criteria are described in [02](02-stage-contract.md) §2, “Implementation Form of Cross-Layer
Contract Keys”.

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> with the unqualified key `"Type.method"`)—its risk profile is different (definition-order or
> duplicate-name mismatch rather than span mismatch), and SSA conversion does not address it (see
> [04](04-ssa.md), mechanism three). Therefore, the number of span-keyed contracts is **2**
> (`ReleasePlan` / `overload_resolutions`).

### Existing Test Assets

The good news is that the raw material for the criteria is ample:

| Asset                               | Scale                                                                                                                                                             | Can Be Used For                                                                                                |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- |
| `tests/yaoxiang/**/*.yx`            | **293 corpus files**, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All are single-file paths**—see the limitation below | End-to-end behavioral differential (**single-file side only**)                                                 |
| `src/std/tests/*.yx`                | A batch                                                                                                                                                           | Standard-library behavioral differential                                                                       |
| `tests/integration/`                | 18 modules / 5,846 lines                                                                                                                                          | CLI end-to-end testing (of which the 27 tests in `multifile.rs` provide the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1,131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, round-tripping each opcode)                                 | Bytecode-layer round-tripping                                                                                  |

> **⚠️ Structural limitation of corpus coverage (added 2026-10-03)**
>
> There is **no `yaoxiang.toml` anywhere under `tests/`** (measured: 0). Therefore, all 293 corpus
> files take the `standalone` branch of `check_files_with_diagnostics` at
> `util/diagnostic/mod.rs:565` → `check_single_file` → **`Pipeline::run` (single-file path)**.
>
> **Consequence**: The third layer of criteria can **only validate changes to the single-file
> path**. For the multi-file side of [`02`](02-stage-contract.md) (`orchestrator`’s `check_project`
> / `compile_project` / `check_source_in_project` / `compile_embedded_module`) and the multi-file
> behavior of [`03`](03-type-unification.md) / [`04`](04-ssa.md), **there is currently no corpus
> coverage**.
>
> **A multi-file corpus layer must be established in P2**. Otherwise, the largest refactoring
> phase—the “Unified Driver”—has no executable criterion. The 27 tests in
> `tests/integration/multifile.rs` are the only existing multi-file-side coverage, but they test
> semantic outcomes rather than compilation-stage contracts.

**However, these assets share a common defect**: they test “input → output” rather than whether the
intermediate representation is correct. The correctness of the IR layer currently has **no criterion
at all**.

## Target Design

### Core Principle: Criteria Are Tiered by Refactoring Category

**This is the most important point in this document.** Using a single criterion (usually “all IR
snapshots are equal”) for every kind of refactoring is wrong, because some refactorings
**necessarily change the shape of the IR**.

| Refactoring Category                                                                  | Criterion Type                                                                      | Strength  | Relevant Document                             |
| ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | --------- | --------------------------------------------- |
| **C1 Pure Relocation** (splitting files, changing directories, extracting submodules) | Normalized IR snapshot **zero-diff**                                                | Strongest | Checker split in `02`; lowering split in `04` |
| **C2 Orchestration Change** (phasing, unified Driver)                                 | Same **diagnostic set** at every entry point + same corpus behavior                 | Strong    | `02`                                          |
| **C3 Type-Representation Convergence**                                                | Same **diagnostic codes and messages** (order may be normalized)                    | Strong    | `03`                                          |
| **C4 IR Shape Change** (SSA conversion)                                               | **Behavioral equivalence** (identical execution results) + IR structural invariants | Medium    | `04`                                          |
| **C5 Frontend Paradigm Change** (grammar-driven)                                      | Same AST snapshot + **identical diagnostic code+span item by item** + same behavior | Strong    | `05`                                          |
| **C6 Pure Deletion**                                                                  | No equivalence criterion; only confirm that there are no references                 | —         | `06`                                          |

**The distinction between C1 and C4 is crucial**: C1 requires the IR to be byte-for-byte identical
(any change is a regression); C4 acknowledges that the IR will change and instead uses “identical
program behavior + IR satisfying the invariants”.

> **⚠️ C5′ explicitly does not exist**
>
> The diagnostic requirements for the error-recovery dimension are **not relaxed**: the set of
> synchronization points in `ParserState::synchronize()` and the `Expr::Error` / `StmtKind::Error`
> placeholders jointly determine each diagnostic’s code and span. When changes to the grammar
> surface or precedence table touch these contracts, they must remain identical item by item.
> Failure to do so is an implementation defect and **does not justify relaxing the criteria**.
>
> If testing reveals that a change cannot preserve existing diagnostics, the correct action is to
> **report the finding truthfully and reassess the design (including “maintain the status quo”)**,
> **not to modify the criteria**.

### Three Layers of Criteria

#### First Layer: IR Static Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is much
stronger than snapshots because it checks **semantic invariants** rather than a specific shape.

| Invariant                                                                          | Defects Caught                                                                                                                      | Typical Cause                                                 |
| ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **Use-before-def dominance**                                                       | Every read of `Operand::Local(n)` must have a definition path on the CFG that dominates the current point                           | Register misalignment, missing restore                        |
| **Uniqueness of value definitions** (under SSA form only)                          | Every SSA value must have exactly one definition point; a merge point must have a `Phi`                                             | Correctness of the SSA conversion itself                      |
| **Phi consistency**                                                                | The number of `Phi` inputs must equal the number of corresponding predecessor basic blocks, and every input type must be consistent | Missing predecessor, type mismatch                            |
| **Jump target exists**                                                             | The label of every jump must exist in `blocks`                                                                                      | Translation error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global slot out of range**                                                       | For `Operand::Global(i)`, `i < globals.len()`                                                                                       | Incorrect slot allocation                                     |
| **Type consistency**                                                               | The `MonoType` of an instruction’s `dst` and `src` must be compatible                                                               | Type-representation bridging error                            |
| **Inner isolation** (corresponding to the explicit promise at `ir_gen.rs:248-249`) | Function A’s `cur_locals` must not contain a temporary name from function B                                                         | The six save/restore contracts                                |

**The verifier must exist before SSA conversion**, and it must **first pass on the current (non-SSA)
IR**—otherwise it cannot be used to prove equivalence before and after the transformation.

#### Second Layer: Normalized IR Snapshots (Covers C1/C3/C5)

IR snapshots must be **normalized**. Otherwise, any change in register numbering will cause the full
diff to fail:

| Normalization Item      | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| ----------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Strip `Span`            | Set every span field to a sentinel value. **This only became fully effective as of WBS 6.6.12**: previously, the `type_decl` line printed the Debug text of the type declaration carrier’s `ast::Type`, and measurements showed that **100% of span leakage in IR snapshots came from that line** (96 lines / 69 files); after the carrier was replaced with the IR-native narrowed shape, spans no longer appear anywhere in the snapshot |
| Rename temporary values | Rename in order of first appearance to `%0 %1 %2 ...`, **preserving the definition-use topological order**                                                                                                                                                                                                                                                                                                                                 |
| Relativize global slots | Renumber in order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                                                    |
| Sort predecessors       | Sort `Phi` inputs by predecessor label (`successors` has not been included in snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                                              |
| Sort struct fields      | Only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                                                    |

**The normalization tool’s output must be checked in** under `src/middle/ir/tests/snapshots/`,
explicitly updated when the IR definitions change, and manually reviewed when the diff is produced.

**Known limitation (must be stated explicitly)**: Normalization erases the information about “which
register the Nth argument used”, so **the second layer alone is insufficient to cover Defect Class
2**. During C1, the safety of `arg_regs` reordering must be guaranteed jointly by the first layer’s
dominance checks and corpus behavioral differentials.

#### Third Layer: End-to-End Corpus Differential (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx` once before and once
after the change, then compare:

| Comparison Target      | Normalization Rule                                                                                                            |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is not compared** (type-representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                              |
| Runtime stdout/stderr  | Compare after sorting                                                                                                         |
| `dump_bytecode` output | Compare only during C1/C2 (the bytecode may change with the IR)                                                               |

**Behavioral differentials during C4 (SSA conversion) must cover**: the three ownership transfers
ref/borrow/move, closure captures, currying (`generate_curry_*`), spawn and iterator for, sum-type
pattern matching, existential forcing points, `?` / Try propagation, method overloading
(`overload_resolutions` span keying), and the Drop sequence for refinement constraints
(`ReleasePlan`).

**Performance baseline**: A corpus differential guarantees “identical behavior” but not “identical
elapsed time”. While establishing the differential baseline in P2, use the `criterion` crate already
present in dev-dependencies to establish and check in 2–3 smoke benchmarks (full-corpus compilation
time / interpreter throughput for a typical program / CLI cold start) as performance criteria for
later pipeline changes. Removing slot reuse, expanding a `Phi` into a chain of Moves, and adding a
Driver indirection layer can all change elapsed time; without a baseline, no one can catch such
regressions.

### Dedicated Criteria for Correctness-Vulnerability Fixes

The vulnerability that [`02`](02-stage-contract.md) is intended to fix needs an **independent
criterion** and must not be mixed into the three layers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // The single-file and multi-file paths must produce equal diagnostic sets for the same source containing x: Sorted(3)
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must first be written to fail** (red), confirming that it can catch the existing
vulnerability, before the fix begins. If it unexpectedly passes, the vulnerability analysis must be
reviewed again.

Similar criteria (paired with [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                | Defect Blocked                                                                                                                                     |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_program_stage_coverage`        | Every `Program::stages()` ⊆ `Stage::ALL` and equals the expected array                                                                   | A stage being omitted from the wiring in the future                                                                                                |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                          | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                                      |
| `test_release_plan_spans_consumed`   | The `PlanId` set produced by ownership ⊆ the set consumed during IR construction (**settled by structural identity, with no allowlist**) | `ReleasePlan` span keys silently dropping Drop (historical form; after the key migration, the consumption ledger and `W1090` provide the backstop) |
| `test_overload_resolutions_consumed` | Corpus file by file: overload-resolution output ⊆ consumption, with an **evidence floor** of `examined ≥ 1` / actually consumed `≥ 2`    | Resolution entries being silently discarded (silent wrong answers from falling back to the default binding)                                        |
| `test_obligations_drained`           | CI fails if any `Obligations` field has no consumption point anywhere in the repository                                                  | The entire class of defects                                                                                                                        |

### Routing Criteria for Semantic Corrections (D59)

RFC-039’s refactoring contract consists of **tiered equivalence (C1–C6) plus a dedicated
semantic-correction channel** (P3 / P3.5 + decision registry). The constraints “C5′ does not exist”
and “no relaxation whatsoever” govern the **strength of the criteria**, not the requirement that
incorrect semantics must remain unchanged. There is only one **decidable entry criterion** for
routing:

> **Question: Does the old behavior agree with the written specification?** (Criterion = whether an
> RFC/SPEC section can be identified and a minimal counterexample provided)

- **A section can be identified**: The old behavior violates a clause—something that should have
  been reported was not, something that should have passed failed, or it silently produced the wrong
  result—and the counterexample is reproducible ⇒ **Types A/B/C may be fixed alongside the
  refactoring**.
- **No section can be identified** (the specification is silent or ambiguous, or the old behavior
  was already compliant) ⇒ **Types D/E/F require prior user arbitration**.

**“Success” is not determined by whether the compiler accepts the program**: A program mistakenly
accepted by the compiler is not a success—the acceptance itself is the defect to be fixed. Recording
it as a success means making the criteria protect the defect.

**All five A/B/C conditions are indispensable**:

1. **Red before green**—the red criterion must exist first and must currently be genuinely red (a
   self-check item in [HOWTO](../HOWTO.md)). “Green then red” does not count: without a red
   criterion, it is impossible after the fact to distinguish a “fix” from a “regression”.
2. **No change to the externally observable behavior of programs that originally complied with the
   specification**—programs that were originally compliant and running correctly must not become
   failures because of the change, and their existing diagnostics (code / message / exit code) must
   not change. It is **permitted** for a path that originally violated the specification to begin
   failing or to become more conspicuous (no diagnostic → adding a W/E code, increasing severity,
   etc.)—that is precisely the correction itself.
3. **Registration in the same commit**—the corresponding WBS row must be annotated with the error
   type (A/B/C) + **the affected body text must be corrected in place** (the body describes only the
   current state; the before/after diff and red→green evidence are retained in the commit
   message/record) + the PR’s required “Error type” line.
4. **Baseline regenerated in the same commit + manual diff review** (IR snapshot / corpus
   differential). Classification is **not** a reason to exempt this review.
5. **Clause + counterexample**—the commit message and the PR’s “Error type” line must state the
   **section number** of the RFC/SPEC and a **minimal counterexample** for the behavior (a
   compilable source snippet or a command and its output). If this cannot be provided ⇒ the change
   must not be handled as A/B/C and must fall back to D/E/F.

| Type                                                     | Criterion                                                                                       | Typical Form                                                                                                                                                                                                         | Precedent                           |
| -------------------------------------------------------- | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| **A Silent Failure**                                     | An error that should have been reported is swallowed                                            | Empty `Unproven` branch, silently missing solver, `unwrap_or_default` degradation                                                                                                                                    | 3.3 / 3.4.1 (W1063) / 3.4.2 (W1081) |
| **B Silent Mismatch**                                    | Key mismatch / choosing between parallel representations / span-keyed misalignment              | Span key silently dropping Drop, two representations of the same concept                                                                                                                                             | 3.4.5 / D20 / D57                   |
| **C Undefined Behavior and Uncontrolled Resource Usage** | Crash, stack overflow, uninitialized slot, bytecode version mismatch, silently incorrect answer | Pathological generic recursion (compile-time stack overflow), two hard-coded `.42` discard sites (the third is a false positive on a dead field), bare-name ambiguity randomly dispatched to the wrong value (3.8.2) | 3.4.8 ①/② / D52                     |

**If no clause can be identified, or the old behavior was already compliant but the existing
behavior must change → Types D/E/F still require prior user arbitration** (see “Mandatory When
Requesting User Arbitration” in the repository-root `AGENTS.md`):

| Type                          | Criterion                                                                                                                         | Example                   |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| **D User-Visible Semantics**  | The externally observable surface of diagnostic code additions/removals/changes, external error text, module semantics, exit code | D54 / D55 / RFC-029g      |
| **E External Contract Table** | The error-code table, opcode table, type table, or entry-stage table themselves                                                   | D1 / D6 / D12 / D20 / D23 |
| **F RFC Design Change**       | Metatype universe, new E code, wholesale removal of syntax                                                                        | D53 / RFC-033 / RFC-029g  |

**An unwritten specification ≠ a specification violation**: If the specification is silent or
ambiguous, the change must always fall back to D/E/F. “I think the new behavior is more correct” is
not an entry criterion.

**Primary-error attribution**: A change is classified by its **primary error type**. Behavior
changes incidentally included in the minimal change set for the same root cause are listed
separately on the PR’s “D3 patch determination” line (precedent: 3.4.8 ① has a primary Type C
defect, with three incidental Type A asymmetric defects).

**Relationship to C1/C2**: Type A/B/C changes **must not** be declared as C1 (byte-for-byte
unchanged) or C2 (identical diagnostic sets), because those categories are defined as
behavior-preserving. Incidental fixes must be declared as the corresponding category among C3/C4/C6.

**Why not use a thematic allowlist**: [08](08-maintenance-mechanism.md) already states that “the
exemption count itself enters the gate report”; a list will inevitably expand. Cases involving a
primary error category plus incidental fixes will inevitably fall on the boundary. The entry
criterion is boolean-decidable.

### Regression Gates

Add CI checks (structured consistently with the existing conventions in `scripts/ci/`):

| Check                                           | Trigger                                                                   | Failure Condition                                                                                                                                  |
| ----------------------------------------------- | ------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`                       | Type C1/C3/C5 changes                                                     | Snapshot files differ but the commit message does not contain the `snapshot-update` marker                                                         |
| ~~`check-ir-verifier.sh`~~ (retired 2026-12-02) | All IR changes                                                            | The criterion is now borne by the test suite’s `test_verify_loose_corpus_green` (`cargo test --lib` executes it); the redundant script was retired |
| `check-corpus-parity.py`                        | Type C2/C4/C5 changes                                                     | Corpus differential is non-empty                                                                                                                   |
| ~~`check-stage-contract.py`~~ (not created)     | All                                                                       | The criterion is handled by the Rust test in `src/driver/tests/stage.rs`; no separate script is used                                               |
| `check-perf-regression.sh`                      | Changes touching the compilation pipeline or execution path (P4/P6/P7/P8) | Performance baseline regression is >10% and the PR provides no explanation                                                                         |

### Binding to Each Companion Document

| Document                                                                     | Must Have First                                                            | Criterion Strength             |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------ |
| [02-stage-contract.md](02-stage-contract.md) (phasing)                       | The vulnerability criterion in this document (red)                         | C2: identical diagnostic sets  |
| [03-type-unification.md](03-type-unification.md) (type representation)       | The first-layer verifier’s type-consistency invariant                      | C3: identical diagnostic codes |
| [04-ssa.md](04-ssa.md) (SSA conversion)                                      | **All three layers**, and the verifier must first pass on the non-SSA form | C4: behavioral equivalence     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (grammar-driven frontend) | AST snapshot + diagnostic criteria                                         | C5: all three                  |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)           | Reference scan                                                             | None                           |

## Key Decisions and Rationale

**Tiering rather than a single criterion.** Using “all IR snapshots are equal” as the criterion for
SSA conversion (C4) would fail immediately, thereby tempting the team to relax the criteria. Tiering
ensures that each step uses a strength it can sustain. Meanwhile, the first-layer verifier covers
dominance checks and turns errors that “cannot be tested” into testable invariants—something
snapshots cannot do. The criterion assets are checked in, evolve with the code, and are not a
one-time investment.

### Directions Not Adopted

- **End-to-end corpus differentials only**—Defect Classes 1/2/3 are precisely those in which “the
  program still ran somehow”; end-to-end differentials are insensitive to them. SSA conversion is
  especially dangerous: skipped register numbers may affect only performance rather than output,
  while a span mismatch that causes Drop to be lost **only manifests under specific inputs**, so the
  corpus may not cover it.
- **IR snapshots only**—snapshots are inherently immune to Defect Class 2 (see “Normalization”), and
  they fail completely during C4.
- **Property-based testing only** (`proptest` is already a dependency)—random programs have
  difficulty covering ownership, existential, refinement, and other paths that require specific
  shapes to be triggered. **However, it can serve as a supplement**: for the first class (simple
  expressions/arithmetic), it is indeed better than a fixed corpus. It is recommended that it be
  introduced as a supplemental criterion for C4 after the corpus differential has stabilized.
- **Refactor first, add tests later**—this is a trap the project has already encountered. The 8
  orphan test trees recorded in [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1,005 lines /
  78 tests that have never run) are products of creating directories first and then failing to wire
  them up. Criteria must precede refactoring.

## Known Limitations and Risks

- **The first-layer verifier requires SSA forward-looking information.** Under non-SSA form, the
  concept of a “unique definition point” does not exist (`Operand::Local(n)` points to a slot that
  may be written multiple times). The verifier therefore needs two modes: `verify_ssa` (strict,
  including Phi checks) and `verify_loose` (only dominance and types, allowing multiple
  definitions). **`verify_loose` must first pass on the existing IR**; this is the largest single
  item of work in the design.
- **The second layer’s normalization misses Defect Class 2.** This is a known limitation and can
  only be addressed jointly by the first and third layers; it cannot be solved by strengthening
  normalization.
- **The third layer’s corpus differential is sensitive to nondeterministic output.** If output from
  the `.yx` corpus depends on hash iteration order or time, the differential may fail spuriously.
  Such corpus files must be identified when the baseline is established.
- **Checking in snapshots introduces maintenance cost.** Whenever the IR definitions change,
  snapshots must be explicitly updated, which requires review discipline.
- **The corpus covers only the single-file path.** There is no `yaoxiang.toml` under `tests/`, and
  all 293 corpus files use the single-file path—see the limitation under “Existing Test Assets”.

> **All open questions originally listed in this section have now been adjudicated.** The individual
> decisions are recorded in the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D64). **This
> document leaves no pending items.**

## See Also

- [RFC-039 Compiler Functional Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — overarching framework
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, the
  repository’s existing example of an “item-by-item round-trip” criterion
- `src/middle/core/tests/bytecode.rs:769-814` — sentinel tests that use `include_str!` to read
  source code for static differential comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — bidirectional set-difference assertions + snapshot
  table, forcing updates whenever a new frontend is integrated
- `ir_gen.rs:248-249` — explicit statement of the physical-adjacency contract for save/restore
  points

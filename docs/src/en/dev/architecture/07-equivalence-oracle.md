# Equivalence Criteria for Refactoring

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture Refactoring](../../rfc/accepted/039-compiler-architecture.md). The
> four-layer model, acceptance-criterion tiering, and execution-phase ordering are covered in the
> main RFC-039 text; see the [index for this directory](index.md) for the positioning of each
> companion document.

## Positioning and Scope

This document defines the criteria for “proving that behavior has not changed” during the
refactoring. The criteria are **tiered by refactoring-step category**, because different categories
require different strengths of equivalence: a pure relocation requires byte-for-byte identity,
whereas SSA transformation necessarily changes the shape of the IR and can establish only behavioral
equivalence.

**This document is a prerequisite for all refactoring.** Without these criteria,
[SSA transformation](04-ssa.md) cannot be implemented safely.

This document **does not cover**: the stage contracts themselves (see `02`), the design for
converging type representations (see `03`), or the dead-code cleanup inventory (see `06`).

## Current State

### The riskiest current code is precisely the code with zero test coverage

`src/middle/core/ir_gen.rs` (8,448 lines):

- The file contains **neither `#[cfg(test)]` nor `mod tests`**.
- Among the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively lock
  down the sentinel behavior of DefId allocation and slot naming; all four assertions in
  `bytecode.rs` that mention ir_gen are **negative assertions** (“ir_gen does not construct a
  particular instruction”).
- In other words, **IR structural invariants (dominance, unique definitions, jump targets, and type
  consistency) currently have zero validation**—exactly what the first-tier criteria in this
  document are intended to fill.

This file also happens to contain three classes of defects that **produce no error when they fail**:

**Defect class 1: Register misalignment.** The file contains six manually written save/restore
statement pairs, separated by more than 70 lines:

| Save point            | Restore point | Enclosing function            |
| --------------------- | ------------- | ----------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`          |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`        |
| `2116`                | `2180`        | Curried intermediate function |
| `2224-2229`           | `2284-2288`   | Innermost curried function    |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`    |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`     |

The file itself states this contract at `ir_gen.rs:248-249`: 「**The save/restore point for
`next_temp` must be physically adjacent; otherwise, names from the inner function will bleed into
the outer function.**」

The consequence of missing one restore is: `next_temp` leaks, and temporary-value numbering skips
values. **The IR remains internally consistent, still passes all checks, and still compiles; only
the values are wrong.** Ordinary assertion tests cannot catch this.

**Defect class 2: Misaligned semantic reordering of `arg_regs`.** `generate_call_expr_ir`
(`7269-8014`, 747 lines) has six branches that share the same `Vec<Operand>` and rewrite it
semantically:

| Line        | Reordering semantics                      |
| ----------- | ----------------------------------------- |
| `7395`      | Namespace call: named-argument reordering |
| `7724`      | Struct construction: field reordering     |
| `7835-7848` | Function call: named-argument reordering  |

Default-value registers are also appended along the way. **A misalignment produces no error, only an
incorrect value.**

This is even more dangerous because this class of error may also go undetected under a
**“canonicalized snapshot”**—if the snapshot tool normalizes temporary register numbers, as is
standard practice, then an error such as “the third argument should have used the fifth register” is
**completely identical** in the snapshot.

**Defect class 3 (eliminated): Silent failure of span-keyed cross-layer contracts.** `ReleasePlan`
previously used `Span` as its key (produced at `layers/ownership.rs:31`), passed it through
`checker.rs:1440`, and ultimately matched it through `self.release_plan.get(&stmt.span)` in `ir_gen`
to emit `Instruction::Drop`; any discrepancy in how the two sides compute spans → **the Drop
instruction silently disappears, with no error**. `overload_resolutions` has the same shape.
**2026-10-13 (RFC-039 D20 / WBS 4.5)**: both contracts were changed to use `PlanId`
**structural-identity keys** (the sole consumption entry points `ReleasePlan::consume` /
`OverloadResolutions::get` perform reading and accounting in the same invocation; a non-empty
difference produces an E-level `W1090`), reducing this class of defects to zero—the implemented form
and criteria are described in [02](02-stage-contract.md) §2, “Implementation Form of Cross-Layer
Contract Keys.”

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> whose key is the unqualified `"Type.method"`)—its risk profile differs (definition-order or
> duplicate-name mismatch rather than span mismatch), and SSA transformation does not solve it (see
> [04](04-ssa.md), mechanism three). Therefore, there are **2** span-keyed contracts (`ReleasePlan`
> / `overload_resolutions`).

### Existing Test Assets

The good news is that there are sufficient raw materials for the criteria:

| Asset                               | Scale                                                                                                                                                             | Can be used for                                                                                            |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `tests/yaoxiang/**/*.yx`            | **293 corpus files**, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All use single-file paths**—see the limitation below | End-to-end behavioral differential (**single-file side only**)                                             |
| `src/std/tests/*.yx`                | A batch of files                                                                                                                                                  | Standard-library behavioral differential                                                                   |
| `tests/integration/`                | 18 modules / 5,846 lines                                                                                                                                          | CLI end-to-end testing (of which the 27 tests in `multifile.rs` are the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1,131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, per-opcode round trip)                                      | Bytecode-layer round trip                                                                                  |

> **⚠️ Structural limitation of corpus coverage (added 2026-10-03)**
>
> There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (measured: zero).
> Consequently, all 293 corpus files take the `standalone` branch of `util/diagnostic/mod.rs:565`'s
> `check_files_with_diagnostics` → `check_single_file` → **`Pipeline::run` (the single-file path)**.
>
> **Consequence**: the third-tier criteria can validate **only changes to the single-file path**.
> There is currently **no corpus coverage** for the multi-file side of [02](02-stage-contract.md)
> (`orchestrator`'s `check_project` / `compile_project` / `check_source_in_project` /
> `compile_embedded_module`) or for the multi-file behavior of [03](03-type-unification.md) /
> [04](04-ssa.md).
>
> **A multi-file corpus layer must be established in P2**; otherwise, the largest refactoring
> stage—“Unified Driver”—has no executable acceptance criteria. The 27 tests in
> `tests/integration/multifile.rs` are the only existing multi-file-side coverage, but they test
> semantic outcomes rather than compiler-stage contracts.

**However, these assets share a common defect**: they test “input → output,” not whether the
intermediate representation is correct. The IR layer currently has **no correctness criteria
whatsoever**.

## Target Design

### Core Principle: Criteria Are Tiered by Refactoring Category

**This is the most important point in this document.** Using a single criterion (usually “exact IR
snapshot equality”) for every refactoring type is incorrect, because some refactorings **necessarily
change the shape of the IR**.

| Refactoring category                                                                  | Criterion type                                                                                | Strength  | Documents involved                      |
| ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | --------- | --------------------------------------- |
| **C1 Pure relocation** (splitting files, changing directories, extracting submodules) | Canonicalized IR snapshot **zero-diff**                                                       | Strongest | `02` checker split, `04` lowering split |
| **C2 Orchestration change** (stage-based architecture, Unified Driver)                | Identical **diagnostic sets** at every entry point + identical corpus behavior                | Strong    | `02`                                    |
| **C3 Type-representation convergence**                                                | Identical diagnostic codes and messages (order may be normalized)                             | Strong    | `03`                                    |
| **C4 IR-shape change** (SSA transformation)                                           | **Behavioral equivalence** (identical execution results) + IR structural invariants           | Medium    | `04`                                    |
| **C5 Frontend paradigm change** (grammar-driven)                                      | Identical AST snapshot + **identical diagnostic code+span item by item** + identical behavior | Strong    | `05`                                    |
| **C6 Pure deletion**                                                                  | No equivalence criterion; confirm only that no references remain                              | —         | `06`                                    |

**The distinction between C1 and C4 is critical**: C1 requires byte-for-byte identical IR (any
change is a regression); C4 acknowledges that the IR will change and instead uses “identical program
behavior + satisfaction of IR invariants.”

> **⚠️ C5′ explicitly does not exist**
>
> Diagnostic requirements in the error-recovery dimension are **not relaxed**: the
> synchronization-point set of `ParserState::synchronize()` and the `Expr::Error` /
> `StmtKind::Error` placeholders jointly determine each diagnostic’s code and span; changes to the
> syntactic surface or precedence table that touch these contracts must preserve them item by item.
> Failure to do so is an implementation defect and **does not justify relaxing the criteria**.
>
> If testing reveals that a change cannot preserve the existing diagnostics, the correct action is
> to **report the finding faithfully and reassess the proposal** (including “retain the status
> quo”), **not to modify the criteria**.

### Three-Tier Criteria

#### First Tier: IR Static Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is much
stronger than snapshots because it checks **semantic invariants**, not a concrete shape.

| Invariant                                                                             | Defects caught                                                                                                                      | Typical cause                                                 |
| ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **Use-before-def dominance**                                                          | For every `Operand::Local(n)` read, the CFG must contain a definition path that dominates the current point                         | Register misalignment, omitted restore                        |
| **Value-definition uniqueness** (only in SSA form)                                    | Every SSA value must have exactly one definition point; joins must contain a `Phi`                                                  | Incorrectness of the SSA transformation itself                |
| **Phi consistency**                                                                   | The number of `Phi` inputs must equal the number of corresponding predecessor basic blocks, and every input type must be consistent | Missing predecessor, type mismatch                            |
| **Jump target exists**                                                                | Every jump label must exist in `blocks`                                                                                             | Translation error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global slot bounds**                                                                | `Operand::Global(i)` must satisfy `i < globals.len()`                                                                               | Slot-allocation error                                         |
| **Type consistency**                                                                  | An instruction’s `dst` and `src` must have compatible `MonoType`s                                                                   | Bridged type-representation error                             |
| **Inner isolation** (corresponding to the explicit commitment at `ir_gen.rs:248-249`) | Function A’s `cur_locals` must not contain a temporary name from function B                                                         | The six save/restore contracts                                |

**The verifier must exist before SSA transformation**, and it must **first pass on the current
(non-SSA) IR**; otherwise, it cannot be used to prove equivalence before and after the
transformation.

#### Second Tier: Canonicalized IR Snapshots (Covers C1/C3/C5)

IR snapshots must be **canonicalized**; otherwise, any change in register numbering will cause the
full diff to fail:

| Canonicalization item   | Rule                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ----------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Strip `Span`            | Set all span fields to a sentinel value. **This item only truly takes effect starting with WBS 6.6.12**: previously, the `type_decl` line printed the `ast::Type` Debug text of the type-declaration carrier, and measurements showed that **100% of span leakage in IR snapshots came from that line** (96 lines / 69 files); after the carrier was changed to an IR-native narrowed shape, spans no longer appear anywhere in the snapshot |
| Rename temporary values | Rename them to `%0 %1 %2 ...` in order of first appearance, **preserving definition-use topological order**                                                                                                                                                                                                                                                                                                                                  |
| Relativize global slots | Renumber them in order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                                                 |
| Sort predecessors       | Sort `Phi` inputs by predecessor label (`successors` has not entered snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                                                         |
| Sort struct fields      | Sort only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                                                 |

**The canonicalization tool’s output must be checked in** (`src/middle/ir/tests/snapshots/`),
explicitly updated whenever the IR definition changes, and manually reviewed when updating the diff.

**Known limitation (must be documented)**: canonicalization erases the information of “which
register the Nth argument uses,” so **the second tier alone is insufficient to cover defect class
2**. During C1, the safety of `arg_regs` reordering must be guaranteed jointly by the first tier’s
dominance checks and the corpus behavioral differential.

#### Third Tier: End-to-End Corpus Differential (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx` once before and once
after the change, and compare:

| Comparison target      | Normalization rule                                                                                                                        |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is excluded from comparison** (type-representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                                          |
| Runtime stdout/stderr  | Compare after sorting                                                                                                                     |
| `dump_bytecode` output | Compare only during C1/C2 (bytecode may change with the IR)                                                                               |

**The behavioral differential during C4 (SSA transformation) must cover**: all three
ownership-transfer forms, ref/borrow/move; closure captures; currying (`generate_curry_*`); spawn
and iterator for; sum-type pattern matching; existential coercion points; `?` / Try propagation;
method overloading (`overload_resolutions` span keying); and the Drop sequence for refinement
constraints (`ReleasePlan`).

**Performance baseline**: the corpus differential guarantees “identical behavior,” not “identical
elapsed time.” In P2, while establishing the differential baseline, use the `criterion`
dev-dependency already present to create and check in 2–3 smoke benchmarks (whole-corpus compilation
time / interpretation throughput for a typical program / CLI cold-start time) as the performance
criteria for subsequent pipeline changes—removing slot reuse, expanding `Phi` into Move chains, or
adding a Driver indirection layer may all affect elapsed time, and without a baseline no one will
catch such regressions.

### Dedicated Criteria for Correctness Holes

The hole that [`02`](02-stage-contract.md) is intended to fix requires an **independent criterion**
and must not be mixed into the three tiers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // For the same source containing x: Sorted(3), the diagnostic sets from the single-file and multi-file paths must be identical.
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must first be written to fail** (red), confirming that it can capture the existing hole
before the fix begins. If it unexpectedly passes, the vulnerability analysis must be reviewed again.

Companion criteria (paired with [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                                        | Defect blocked                                                                                                                                      |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_program_stage_coverage`        | Every `Program::stages()` is a subset of `Stage::ALL` and equals the expected array                                                                              | A stage that is not wired in in the future                                                                                                          |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                                                  | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                                       |
| `test_release_plan_spans_consumed`   | The set of `PlanId`s produced by ownership is a subset of the set consumed during IR construction (**settled by structural identity, with no allowlist**)        | Silent loss of Drop due to a `ReleasePlan` span key (historical form; after key migration, the consumption ledger and `W1090` provide the backstop) |
| `test_overload_resolutions_consumed` | Corpus, file by file: produced overload resolutions are a subset of consumed resolutions, and the **evidence floor** is `examined ≥ 1` / actually consumed `≥ 2` | Silent loss of resolution entries (a silent wrong answer caused by falling back to the default binding)                                             |
| `test_obligations_drained`           | CI fails if any field of `Obligations` has no consumption point anywhere in the repository                                                                       | This entire class of defects                                                                                                                        |

### Routing Criteria for Semantic Corrections (D59)

RFC-039’s refactoring contract is **tiered equivalence (C1–C6) plus a dedicated semantic-correction
channel** (P3 / P3.5 + the decision registry): the constraints “C5′ does not exist” and “no
relaxation whatsoever” govern **the strength of the criteria**, not the requirement that erroneous
semantics be preserved exactly. There is only one **decidable entry criterion** for routing:

> **Question: Is the old behavior consistent with the written specification?** (The criterion is
> whether an RFC/SPEC section number can be identified and a minimal counterexample provided.)

- **It can be identified**: The old behavior violates a clause—it should have reported but did not,
  should have passed but did not, or silently produced the wrong result—and the counterexample is
  reproducible ⇒ **classes A/B/C may be fixed alongside the refactoring.**
- **It cannot be identified** (the specification is silent or ambiguous, or the old behavior was
  already compliant) ⇒ **classes D/E/F require prior user adjudication.**

**“Success” does not depend on whether the compiler accepts the program**: a program that the
compiler incorrectly accepts does not count as success—the acceptance itself is the defect that must
be fixed. Recording it as success would cause the rules to protect the defect.

**All five A/B/C requirements are indispensable**:

1. **Red before green**—the red criterion must exist first and must currently fail
   ([HOWTO](../HOWTO.md) self-check). “Green before red” does not count: without a red criterion, a
   “fix” cannot subsequently be distinguished from a regression.
2. **Do not change the externally observable behavior of programs that previously complied with the
   specification**—a program that was previously compliant and ran correctly must not fail because
   of this change, and its existing diagnostics (code / message / exit code) must not change. It is
   **permitted** for paths that previously violated the specification to fail or become more
   conspicuous (previously no diagnostic → a new W/E code, a severity increase, etc.)—that is
   precisely the correction itself.
3. **Register in the same commit**—the corresponding WBS line identifies the error type (A/B/C) and
   **corrects the affected body in place** (the body describes only the current state; the
   before/after correction diff and red→green evidence are retained in the commit message/record),
   and the PR’s required “Error Type” field is completed.
4. **Regenerate the baseline in the same commit + manually review the diff** (IR snapshot / corpus
   differential). The classification is **not** grounds for exempting this review.
5. **Clause + counterexample**—the commit message and the PR’s “Error Type” line must identify the
   RFC/SPEC **section number** and provide the behavior’s **minimal counterexample** (a compilable
   source snippet or a command and its output). If this cannot be provided, the change must not be
   handled as A/B/C and must fall back to D/E/F.

| Class                                                  | Criterion                                                                                       | Typical form                                                                                                                                                                                                           | Precedent                           |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| **A Silent failure**                                   | An error that should have been reported is swallowed                                            | Empty `Unproven` branch, silent missing solver, `unwrap_or_default` degradation                                                                                                                                        | 3.3 / 3.4.1 (W1063) / 3.4.2 (W1081) |
| **B Silent mismatch**                                  | Key mismatch / choosing between parallel representations / span-key misalignment                | Silent loss of Drop due to a span key, the same concept represented in two forms                                                                                                                                       | 3.4.5 / D20 / D57                   |
| **C Undefined behavior and uncontrolled resource use** | Crash, stack overflow, uninitialized slot, bytecode version mismatch, silently incorrect answer | Pathological generic recursion (compile-time stack overflow), two hard-coded `.42` discards (the third is a false positive caused by a dead field), bare-name ambiguity randomly dispatched to the wrong value (3.8.2) | 3.4.8 ①/② / D52                     |

**If no clause can be identified, or the old behavior was already compliant and the existing
behavior is to change, classes D/E/F still require prior user adjudication** (see “When Requesting
User Adjudication (Mandatory)” in the repository-root `AGENTS.md`):

| Class                          | Criterion                                                                                                                                | Examples                  |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| **D User-visible semantics**   | Externally observable aspects of diagnostic-code additions/removals/changes, externally visible error text, module semantics, exit codes | D54 / D55 / RFC-029g      |
| **E External contract tables** | The error-code table, opcode table, type table, and entry-stage table themselves                                                         | D1 / D6 / D12 / D20 / D23 |
| **F RFC design change**        | Metatype universe, new E codes, wholesale removal of syntax                                                                              | D53 / RFC-033 / RFC-029g  |

**A silent specification does not mean a specification violation**: whenever the specification is
silent or ambiguous, fall back to D/E/F—“I think the new behavior is more correct” is not an entry
criterion.

**Primary-error attribution**: classify each change by its **primary error type**; list behavior
changes incidentally included in the minimal fix set for the same root cause separately on the PR’s
“D3 patch determination” line (precedent: 3.4.8 ① has a primary error of class C, with three
asymmetrical class A defects fixed incidentally).

**Relationship to C1/C2**: changes of classes A/B/C **must not** be declared as C1 (byte-for-byte
invariance) or C2 (identical diagnostic sets), because the definitions of those classes are
behavioral invariance. Incidental corrections should instead be declared under the corresponding
category among C3/C4/C6.

**Why not use a thematic allowlist**: [08](08-maintenance-mechanism.md) already states that “the
exemption count itself appears in the gate report”; the list will grow without bound, and cases
involving “one primary error class + incidental fixes” inevitably fall on the boundary. The entry
criterion is boolean-decidable.

### Regression Gates

Add the following CI checks (following the existing conventions in `scripts/ci/`):

| Check                                           | Trigger                                                                   | Failure condition                                                                                                                                       |
| ----------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`                       | C1/C3/C5 changes                                                          | Snapshot files differ, but the commit message does not contain the `snapshot-update` marker                                                             |
| ~~`check-ir-verifier.sh`~~ (retired 2026-12-02) | All IR changes                                                            | The criterion is now covered by the test suite’s `test_verify_loose_corpus_green` (`cargo test --lib` executes it); the script was retired as redundant |
| `check-corpus-parity.py`                        | C2/C4/C5 changes                                                          | The corpus differential is non-empty                                                                                                                    |
| ~~`check-stage-contract.py`~~ (not built)       | All                                                                       | The criterion is covered by the Rust test in `src/driver/tests/stage.rs`; no standalone script is provided                                              |
| `check-perf-regression.sh`                      | Changes touching the compilation pipeline or execution path (P4/P6/P7/P8) | Performance-baseline regression is >10%, and the PR provides no explanation                                                                             |

### Bindings to Companion Documents

| Document                                                                     | Must have first                                                           | Criterion strength             |
| ---------------------------------------------------------------------------- | ------------------------------------------------------------------------- | ------------------------------ |
| [02-stage-contract.md](02-stage-contract.md) (stage-based architecture)      | The vulnerability criterion in this document (red first)                  | C2: identical diagnostic sets  |
| [03-type-unification.md](03-type-unification.md) (type representation)       | The type-consistency invariant from the first-tier verifier               | C3: identical diagnostic codes |
| [04-ssa.md](04-ssa.md) (SSA transformation)                                  | **All three tiers**, and the verifier must first pass on the non-SSA form | C4: behavioral equivalence     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (grammar-driven frontend) | AST snapshot + diagnostic criteria                                        | C5: all three are used         |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)           | Reference scan                                                            | None                           |

## Key Decisions and Rationale

**Tiering rather than a single criterion.** Using “exact IR snapshot equality” as the criterion for
SSA transformation (C4) would fail immediately, tempting the team to relax the criteria; tiering
ensures that each step uses the strength it can bear. At the same time, the first-tier verifier
covers dominance checks, turning errors that “cannot be tested” into testable invariants—something
snapshots cannot do. The criterion assets are checked in and evolve with the code; they are not a
one-time investment.

### Rejected Directions

- **End-to-end corpus differential only**—defect classes 1/2/3 are precisely those where “the
  program still runs to completion in some way,” so the end-to-end differential is insensitive to
  them. SSA transformation is especially dangerous: skipped temporary-register numbers may affect
  only performance rather than output, while Drop loss caused by a span mismatch may manifest only
  for particular inputs and may not be covered by the corpus.
- **IR snapshots only**—snapshots are inherently immune to defect class 2 (see the
  “Canonicalization” section), and they fail completely during C4.
- **Property-based testing only** (`proptest` is already a dependency)—random programs have
  difficulty covering ownership, existentials, refinements, and other paths that require a
  particular shape to trigger. **It can, however, serve as a supplement**: for class 1 (simple
  expressions/arithmetic), it is indeed better than a fixed corpus. It is recommended for
  introduction as a supplementary criterion during C4 once the corpus differential is stable.
- **Refactor first and add tests afterward**—this project has already encountered that trap. The
  eight orphan test trees recorded in [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1,005
  lines / 78 tests that have never run) are the product of creating directories first and then
  failing to wire them up. The criteria must precede the refactoring.

## Known Limitations and Risks

- **The first-tier verifier requires SSA lookahead information.** In non-SSA form, the concept of a
  “unique definition point” does not exist (`Operand::Local(n)` refers to a slot that may be written
  multiple times). The verifier therefore needs two modes: `verify_ssa` (strict, including Phi
  checks) and `verify_loose` (dominance and types only, allowing multiple definitions).
  **`verify_loose` must first pass on the existing IR**; this is the largest single workload item in
  this design.
- **Second-tier canonicalization misses defect class 2.** This is a known limitation and can only be
  addressed jointly by the first and third tiers; it cannot be solved by strengthening
  canonicalization.
- **The third-tier corpus differential is sensitive to nondeterministic output.** If a `.yx` corpus
  file produces output that depends on hash iteration order or time, the differential may fail
  spuriously. Such corpus files must be identified and filtered out when establishing the baseline.
- **Checking in snapshots creates maintenance overhead.** Whenever the IR definition changes,
  snapshots must be explicitly updated, which requires review discipline.
- **The corpus covers only the single-file path.** There is no `yaoxiang.toml` under `tests/`, and
  all 293 corpus files use the single-file path—see the limitation under “Existing Test Assets.”

> **All open questions originally listed in this section have been adjudicated.** Individual
> decisions are recorded in the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D50). **No
> pending items remain in this document.**

## See Also

- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — the overarching master plan
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, the
  repository’s existing exemplar of an “item-by-item round trip” criterion
- `src/middle/core/tests/bytecode.rs:769-814` — a sentinel test that uses `include_str!` to read
  source code for static differential comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — bidirectional set-difference assertions + a
  snapshot table, requiring explicit updates when a new frontend is integrated
- `ir_gen.rs:248-249` — the explicit statement of the physical-adjacency contract for save/restore
  operations

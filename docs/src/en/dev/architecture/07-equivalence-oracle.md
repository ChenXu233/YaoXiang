# Refactoring Equivalence Criteria

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). See the main
> text of RFC-039 for the four-layer model, tiering of acceptance criteria, and ordering of
> execution phases; see the [index for this directory](index.md) for the role of each companion
> document.

## Positioning and Scope

This document defines the criteria for “how to prove that behavior has not changed” during
refactoring. The criteria are **tiered by refactoring-step category**—different categories require
different strengths of equivalence: pure relocation requires byte-for-byte identity, whereas SSA
conversion necessarily changes the shape of the IR and can only be judged behaviorally equivalent.

**This document is a prerequisite for all refactoring.** Without criteria,
[SSA conversion](04-ssa.md) cannot be safely implemented.

This document **does not cover**: the stage contracts themselves (`02`), the design for converging
type representations (`03`), or the dead-code cleanup inventory (`06`).

## Current State

### The Most Dangerous Code Today Is Exactly the Code with Zero Test Coverage

`src/middle/core/ir_gen.rs` (8448 lines):

- The file contains **no `#[cfg(test)]` and no `mod tests`**
- Of the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively pin down
  the sentinel behavior of DefId allocation and slot naming; all four assertions in `bytecode.rs`
  that mention ir_gen are **negative assertions** (“ir_gen does not construct a particular
  instruction”)
- In other words, IR structural invariants (dominance, unique definitions, jump targets, type
  consistency) currently have **zero verification**—precisely the gap that the first-layer criterion
  is intended to fill

This file also contains exactly three classes of defects that **produce no error when they fail**:

**Defect class 1: Register misalignment.** The file contains six manually paired save/restore
statements, separated by more than 70 lines:

| Save point            | Restore point | Enclosing function          |
| --------------------- | ------------- | --------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`        |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`      |
| `2116`                | `2180`        | curry intermediate function |
| `2224-2229`           | `2284-2288`   | innermost function in curry |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`  |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`   |

The file itself states this contract at `ir_gen.rs:248-249`: “**The save/restore points for
`next_temp` must be physically adjacent; otherwise, inner function names will bleed into the outer
function**.”

The consequence of missing one restore is: `next_temp` leaks, and temporary values skip numbers.
**The IR remains self-consistent, still passes every check, and still compiles—only the values are
wrong.** Ordinary assertion tests cannot catch this.

**Defect class 2: Semantic-rearrangement misalignment in `arg_regs`.** The six branches inside
`generate_call_expr_ir` (`7269-8014`, 747 lines) share the same `Vec<Operand>` and perform semantic
rewrites:

| Line        | Rewriting semantics                       |
| ----------- | ----------------------------------------- |
| `7395`      | Namespace call: named arguments reordered |
| `7724`      | Struct construction: fields reordered     |
| `7835-7848` | Function call: named arguments reordered  |

Default-value registers are also appended along the way. **A misalignment produces no error, only
incorrect values.**

This class of error is even more dangerous because it **may also go undetected under a “normalized
snapshot”**—if the snapshot tool normalizes temporary register numbers away, as is standard
practice, then an error such as “the third argument should have used the fifth register” is
**completely identical** in the snapshot.

**Defect class 3 (eliminated): Silent failure of a span-keyed cross-layer contract.** `ReleasePlan`
once used `Span` as its key (produced by `layers/ownership.rs:31`), passed it through
`checker.rs:1440`, and finally matched it through `self.release_plan.get(&stmt.span)` in `ir_gen` to
emit `Instruction::Drop`; any discrepancy between the two sides’ span calculation → **the Drop
instruction silently disappears, with no error**. `overload_resolutions` belongs to the same
pattern. **On 2026-10-13 (RFC-039 D20 / WBS 4.5)**, both contracts were changed to use `PlanId`
**structural-identity keys** (the unique consumption entry points `ReleasePlan::consume` /
`OverloadResolutions::get`, with the read and accounting occurring in the same call; a nonempty
difference is E-level `W1090`), reducing this class of defects to zero—the implemented form and
criteria are described in [02](02-stage-contract.md) §2, “Implemented Form of Cross-Layer Contract
Keys.”

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> with the unqualified key `"Type.method"`)—so its risk profile differs (a
> definition-order/duplicate-name mismatch rather than a span mismatch), and SSA conversion does not
> address it (see the disposition in [04](04-ssa.md), mechanism three). Therefore, there are **2**
> span-keyed contracts (`ReleasePlan` / `overload_resolutions`).

**Existing Test Assets**

The good news is that the raw materials for the criteria are sufficient:

| Asset                               | Scale                                                                                                                                                             | Can be used for                                                                                             |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `tests/yaoxiang/**/*.yx`            | **293 corpus cases**, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All are single-file paths**—see the limitation below | End-to-end behavioral differencing (**single-file side only**)                                              |
| `src/std/tests/*.yx`                | A collection                                                                                                                                                      | Standard-library behavioral differencing                                                                    |
| `tests/integration/`                | 18 modules / 5846 lines                                                                                                                                           | CLI end-to-end testing (of these, the 27 tests in `multifile.rs` are the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, round-tripping every opcode)                                 | Bytecode-level round trips                                                                                  |

> **⚠️ Structural limitation of corpus coverage (added 2026-10-03)**
>
> There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (measured count: 0).
> Consequently, all 293 corpus cases take the `standalone` branch of `util/diagnostic/mod.rs:565`
> `check_files_with_diagnostics` → `check_single_file` → **`Pipeline::run` (single-file path)**.
>
> **Consequence**: the third-layer criterion can **only validate changes on the single-file path**.
> For the multi-file side of [`02`](02-stage-contract.md) (the `orchestrator`’s `check_project` /
> `compile_project` / `check_source_in_project` / `compile_embedded_module`) and the multi-file
> behavior of [`03`](03-type-unification.md) / [`04`](04-ssa.md), there is **currently no corpus
> coverage**.
>
> **A multi-file corpus layer must be established in P2**; otherwise, the largest refactoring phase,
> “Unified Driver,” has no executable criterion. The 27 tests in `tests/integration/multifile.rs`
> are the only existing multi-file-side coverage, but they test semantic outcomes rather than
> compilation-stage contracts.

**However, all these assets share one defect**: they test “input → output,” not whether the
intermediate representation is correct. There are currently **no criteria at all** for IR-layer
correctness.

## Target Design

### Core Principle: Criteria Are Tiered by Refactoring Category

**This is the single most important point in this document.** Using one criterion (usually “full
equality of IR snapshots”) for every type of refactoring is wrong—some refactorings **necessarily
change the shape of the IR**.

| Refactoring category                                                                  | Criterion type                                                                                | Strength  | Relevant documents                                    |
| ------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- | --------- | ----------------------------------------------------- |
| **C1 Pure relocation** (splitting files, changing directories, extracting submodules) | Normalized IR snapshot **zero-diff**                                                          | Strongest | The checker split in `02`, the lowering split in `04` |
| **C2 Orchestration changes** (staging, unified Driver)                                | Identical **diagnostic sets** at every entry point + identical corpus behavior                | Strong    | `02`                                                  |
| **C3 Type-representation convergence**                                                | Identical **diagnostic codes and messages** (order may be normalized)                         | Strong    | `03`                                                  |
| **C4 IR-shape changes** (SSA conversion)                                              | **Behavioral equivalence** (identical execution results) + IR structural invariants           | Medium    | `04`                                                  |
| **C5 Front-end paradigm changes** (grammar-driven)                                    | Identical AST snapshot + **identical diagnostic code+span item by item** + identical behavior | Strong    | `05`                                                  |
| **C6 Pure deletion**                                                                  | No equivalence criterion required; only confirmation that there are no references             | —         | `06`                                                  |

**The distinction between C1 and C4 is critical**: C1 requires the IR to be byte-for-byte identical
(any change is a regression); C4 acknowledges that the IR will change and instead uses “identical
program behavior + satisfaction of invariants.”

> **⚠️ C5′ explicitly does not exist**
>
> Diagnostic requirements in the error-recovery dimension are **not relaxed**: the
> synchronization-point set of `ParserState::synchronize()` and the `Expr::Error` /
> `StmtKind::Error` placeholders jointly determine each diagnostic’s code and span; changes to the
> grammar surface or precedence table that touch these contracts must preserve them item by item.
> Failure to do so is an implementation defect and **does not constitute grounds for relaxing the
> criteria**.
>
> If testing reveals that a change cannot preserve the current diagnostics, the correct action is to
> **truthfully report that finding and reassess the design** (including “maintain the status quo”),
> **not to modify the criteria**.

### Three Tiers of Criteria

#### Layer 1: IR Static Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is far
stronger than a snapshot because it checks **semantic invariants**, not a concrete shape.

| Invariant                                                                          | Defects caught                                                                                                          | Typical cause                                              |
| ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| **Use-before-def dominance**                                                       | For every `Operand::Local(n)` that is read, there must be a definition path on the CFG that dominates the current point | Register misalignment, missing restore                     |
| **Unique value definition** (only in SSA form)                                     | Every SSA value has exactly one definition point; every merge point must have a `Phi`                                   | Correctness of SSA conversion itself                       |
| **Phi consistency**                                                                | The number of `Phi` inputs == the number of corresponding predecessor basic blocks, and every input type is consistent  | Omitted predecessor, type mismatch                         |
| **Jump target exists**                                                             | Every jump label exists in `blocks`                                                                                     | Rebasing error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global-slot bounds**                                                             | `Operand::Global(i)` satisfies `i < globals.len()`                                                                      | Slot-allocation error                                      |
| **Type consistency**                                                               | An instruction’s `dst` and `src` have compatible `MonoType`s                                                            | Bridging type-representation error                         |
| **Inner isolation** (corresponding to the explicit promise at `ir_gen.rs:248-249`) | Function A’s `cur_locals` does not contain temporary names from function B                                              | The six save/restore contracts                             |

**The verifier must exist before SSA conversion** and must **first pass on the current (non-SSA)
IR**—otherwise, it cannot be used to prove equivalence before and after the transformation.

#### Layer 2: Normalized IR Snapshots (Covers C1/C3/C5)

IR snapshots must be **normalized**; otherwise, any change in register numbering will cause the
entire diff to fail:

| Normalization item         | Rule                                                                                                                                                                                                                                                                                                                                                                                                                            |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Strip `Span`               | Set every span field to a sentinel value. **This only truly holds starting with WBS 6.6.12**: previously, the `type_decl` line printed the `ast::Type` Debug text of the type-declaration carrier, and measurement showed that **100% of span leakage in IR snapshots came from that line** (96 lines across 69 files); after the carrier was changed to an IR-native narrowed shape, no spans appear anywhere in the snapshots |
| Temporary-value renaming   | Rename in order of first appearance as `%0 %1 %2 ...`, **preserving definition-use topological order**                                                                                                                                                                                                                                                                                                                          |
| Global-slot relativization | Renumber in order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                                         |
| Predecessor sorting        | Sort `Phi` inputs by predecessor label (`successors` has not been included in snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                                   |
| Struct-field sorting       | Sort only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                                    |

**The normalization tool’s output must be checked into the repository**
(`src/middle/ir/tests/snapshots/`), explicitly updated whenever the IR definition changes, and
manually reviewed whenever it is updated.

**Known limitation (must be documented)**: normalization erases information about “which register
the Nth argument used,” so **the second layer alone is insufficient to cover defect class 2**.
During C1, the safety of `arg_regs` reordering must rely jointly on the first layer’s dominance
checks and corpus behavioral differencing.

#### Layer 3: End-to-End Corpus Differencing (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx` once before and once
after the transformation, and compare:

| Comparison target      | Normalization rule                                                                                                            |
| ---------------------- | ----------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is not compared** (type-representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                              |
| Runtime stdout/stderr  | Sort, then compare                                                                                                            |
| `dump_bytecode` output | Compare only during C1/C2 (bytecode changes as the IR changes)                                                                |

**Behavioral differencing during C4 (SSA conversion) must cover**: ref/borrow/move ownership
transfers, closure captures, currying (`generate_curry_*`), spawn and iterator-based for loops,
sum-type pattern matching, existential forcing points, `?` / Try propagation, method overload
resolution (`overload_resolutions` span keying), and Drop sequences for refinement constraints
(`ReleasePlan`).

**Performance baseline**: corpus differencing guarantees “identical behavior,” but not “identical
elapsed time.” While establishing the differential baseline in P2, use the `criterion` benchmark
already present in dev-dependencies to create 2-3 smoke benchmarks (whole-corpus compilation time /
typical-program interpretation throughput / CLI cold-start time), check them into the repository,
and use them as the performance criterion for subsequent pipeline-related changes—removing slot
reuse, expanding a `Phi` into a chain of `Move`s, and adding a Driver indirection layer can all
change elapsed time; without a baseline, no one can block such regressions.

### Dedicated Criteria for Correctness Bug Fixes

The bug that [`02`](02-stage-contract.md) is intended to fix needs an **independent criterion** and
must not be mixed into the three layers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // The diagnostic sets must be equal for the single-file and multi-file paths for the same source containing x: Sorted(3)
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must first be written to fail (red)**, confirming that it catches the existing defect
before the fix begins. If it unexpectedly passes, the vulnerability analysis must be re-reviewed.

Similar criteria (accompanying [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                                    | Defect blocked                                                                                                                           |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `test_program_stage_coverage`        | Every `Program::stages()` is a subset of `Stage::ALL` and equals the expected array                                                                          | A stage being omitted in the future                                                                                                      |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                                              | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                            |
| `test_release_plan_spans_consumed`   | The set of `PlanId`s produced by ownership is a subset of the set consumed by IR construction (**settled by structural identity, with no whitelist**)        | `ReleasePlan` span keys silently dropping Drop (historical form; after the key migration, covered by the consumption ledger and `W1090`) |
| `test_overload_resolutions_consumed` | Corpus case by corpus case: overload-resolution production is a subset of consumption, and the **evidence floor** is `examined ≥ 1` / real consumption `≥ 2` | Resolution entries being silently discarded (a silent wrong answer that falls back to the default binding)                               |
| `test_obligations_drained`           | CI fails if any `Obligations` field has no consumption point anywhere in the repository                                                                      | This entire class of defects                                                                                                             |

### Routing Criteria for Semantic Corrections (D59)

RFC-039’s refactoring contract is **graded equivalence (C1–C6) plus a dedicated semantic-correction
channel** (P3 / P3.5 + decision registry): “C5′ does not exist” and “no relaxation whatsoever”
constrain the **strength of the criteria**, not “incorrect semantics must be preserved exactly.”
There is only one **decidable entry criterion** for routing:

> **Question: Is the old behavior consistent with the written specification?** (Criterion = whether
> an RFC/SPEC section can be cited and a minimal counterexample provided)

- **A section can be cited**: the old behavior violates a clause—it should have reported but did not
  / should have passed but did not / silently produced the wrong result—and the counterexample is
  reproducible ⇒ **types A/B/C may be fixed along with the refactoring**.
- **No section can be cited** (the specification is silent or ambiguous, or the old behavior was
  already compliant) ⇒ **types D/E/F must first receive a user decision**.

**“Success” is not determined by whether the compiler accepts the program**: a program that the
compiler mistakenly accepts is not a success—the acceptance itself is the defect to be fixed;
recording it as success means allowing the rules to protect a defect.

**All five A/B/C requirements are indispensable**:

1. **Red before green**—the red criterion must already exist and must currently be genuinely red
   ([HOWTO](../HOWTO.md) self-check item). “Green then red” does not count: without a red criterion,
   it is impossible afterward to distinguish a “fix” from a “regression.”
2. **Do not change the externally visible behavior of programs that “previously complied with the
   specification”**—a program that was previously compliant and able to run correctly must not
   become a failure because of this change, and its existing diagnostics (code / wording / exit
   code) must not change. It is **permitted** for a path that previously violated the specification
   to fail or become more conspicuous (previously no diagnostic → a new W/E code or an increased
   severity are both allowed)—that is precisely the correction itself.
3. **Register it in the same commit**—the corresponding WBS row must be annotated with the error
   type (A/B/C) + **the affected prose must be corrected in place** (the prose describes only the
   current state; the before/after diff and red→green evidence are retained in the commit
   message/record) + the PR’s mandatory “Error type” line is required.
4. **Regenerate the baseline in the same commit + manually review the diff** (IR snapshots / corpus
   differences). The classification is **not** a reason to exempt this review.
5. **Clause + counterexample**—the commit message and the PR’s “Error type” line must state the
   **section number** of the RFC/SPEC and the **minimal counterexample** for that behavior (a
   compilable source snippet or a command and its output); if this cannot be written, the change
   must not be handled as A/B/C and must instead fall back to D/E/F.

| Type                                                   | Criterion                                                                                   | Typical form                                                                                                                                                                                                      | Precedent                           |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------- |
| **A Silent failure**                                   | An error that should have been reported is swallowed                                        | Empty `Unproven` branch, missing solver handled silently, `unwrap_or_default` fallback                                                                                                                            | 3.3 / 3.4.1 (W1063) / 3.4.2 (W1081) |
| **B Silent mismatch**                                  | Key mismatch / choosing one of two parallel representations / span-key misalignment         | Span keys silently dropping Drop, synonymous concepts represented twice                                                                                                                                           | 3.4.5 / D20 / D57                   |
| **C Undefined behavior and uncontrolled resource use** | Crash, stack overflow, uninitialized slot, bytecode version mismatch, silently wrong answer | Pathological generic recursion (compile-time stack overflow), two hard-coded `.42` discards (the third was a false positive for a dead field), bare-name ambiguity randomly dispatched to the wrong value (3.8.2) | 3.4.8 ①/② / D52                     |

**If no clause can be cited, or the old behavior was already compliant but the current behavior is
to change → types D/E/F must still first receive a user decision** (see “Mandatory When Requesting
User Arbitration” in the repository-root `AGENTS.md`):

| Type                           | Criterion                                                                                                                        | Example                   |
| ------------------------------ | -------------------------------------------------------------------------------------------------------------------------------- | ------------------------- |
| **D User-visible semantics**   | The externally visible aspect of adding/removing/changing a diagnostic code, external error text, module semantics, or exit code | D54 / D55 / RFC-029g      |
| **E External contract tables** | The error-code table, opcode table, type table, or entry-stage table itself                                                      | D1 / D6 / D12 / D20 / D23 |
| **F RFC design changes**       | The meta-type universe, new E codes, wholesale removal of syntax                                                                 | D53 / RFC-033 / RFC-029g  |

**An unspecified specification ≠ a specification violation**: whenever the specification is silent
or ambiguous, always fall back to D/E/F—“I think this is more correct” is not an entry criterion.

**Primary-error attribution**: classify each change according to its **primary error type**;
incidental behavior changes bundled into the minimal fix set for the same root cause may be listed
separately on the PR’s “D3 patch determination” line (precedent: 3.4.8 ① is primarily type C, with
three incidental asymmetric type-A defects).

**Relationship to C1/C2**: A/B/C changes **must not** be declared as C1 (byte-for-byte invariance)
or C2 (identical diagnostic sets)—those categories are defined by unchanged behavior; opportunistic
fixes should instead be declared under the corresponding category among C3/C4/C6.

**Why no thematic whitelist**: [08](08-maintenance-mechanism.md) already states that “the exemption
count itself enters the gate report,” and the list will bloat; moreover, cases involving one primary
error plus incidental fixes inevitably fall on the boundary. The entry criterion is
boolean-decidable.

### Regression Gates

Add CI checks (consistent with the existing conventions under `scripts/ci/`):

| Check                                           | Trigger                                                                   | Failure condition                                                                                                                                     |
| ----------------------------------------------- | ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`                       | C1/C3/C5 changes                                                          | The snapshot files have a diff, but the commit message does not contain the `snapshot-update` marker                                                  |
| ~~`check-ir-verifier.sh`~~ (retired 2026-12-02) | All IR changes                                                            | The criterion is now covered by the test suite’s `test_verify_loose_corpus_green` (`cargo test --lib` runs it); the duplicate script has been retired |
| `check-corpus-parity.py`                        | C2/C4/C5 changes                                                          | The corpus differences are nonempty                                                                                                                   |
| ~~`check-stage-contract.py`~~ (not built)       | All                                                                       | The criterion is covered by the Rust test in `src/driver/tests/stage.rs`; no separate script is provided                                              |
| `check-perf-regression.sh`                      | Changes touching the compilation pipeline or execution path (P4/P6/P7/P8) | The performance baseline regresses by >10%, and the PR provides no explanation                                                                        |

### Bindings to the Companion Documents

| Document                                                                        | Must exist first                                                           | Criterion strength             |
| ------------------------------------------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------ |
| [02-stage-contract.md](02-stage-contract.md) (staging)                          | The bug criterion in this document (red first)                             | C2: identical diagnostic sets  |
| [03-type-unification.md](03-type-unification.md) (type representations)         | The type-consistency invariant in the first-layer verifier                 | C3: identical diagnostic codes |
| [04-ssa.md](04-ssa.md) (SSA conversion)                                         | **All three layers**, and the verifier must first pass on the non-SSA form | C4: behavioral equivalence     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (front-end generatorization) | AST snapshot + diagnostic criteria                                         | C5: use all three              |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)              | Reference scan                                                             | None                           |

## Key Decisions and Rationale

**Graded rather than a single criterion.** Using “full equality of IR snapshots” as the criterion
for SSA conversion (C4) would fail outright, tempting the team to relax the criterion; tiering lets
each step use the strength it can support. Meanwhile, the first-layer verifier covers dominance
checking, turning “errors that cannot be tested” into “invariants that can be tested”—something
snapshots cannot do. The criterion assets are checked into the repository and evolve with the code
rather than being a one-time investment.

### Rejected Directions

- **End-to-end corpus differencing alone**—defect classes 1/2/3 are precisely those where “the
  program still ran to completion in some way,” to which end-to-end differencing is insensitive. SSA
  conversion is especially dangerous: a skipped register number may affect only performance rather
  than output, while a Drop lost through span mismatch **manifests only for particular inputs**, and
  the corpus may not cover them.
- **IR snapshots alone**—snapshots are inherently immune to defect class 2 (see the “Normalization”
  section) and fail completely during C4.
- **Property-based testing alone** (`proptest` is already a dependency)—random programs have
  difficulty covering ownership, existential, and refinement paths that require particular shapes to
  be triggered. **However, it can serve as a supplement**: for the first defect class (simple
  expressions/arithmetic), it is indeed better than fixed-corpus coverage and is recommended for
  introduction as a supplementary C4 criterion after corpus differencing has stabilized.
- **Refactoring first and adding tests afterward**—this is a pitfall the project has already
  encountered. The eight orphan test trees recorded in
  [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1005 lines / 78 tests that never ran) are
  the product of creating directories first and then failing to wire them up. The criteria must
  precede the refactoring.

## Known Limitations and Risks

- **The first-layer verifier requires SSA lookahead information.** In the non-SSA form, the concept
  of a “unique definition point” does not exist (`Operand::Local(n)` points to a slot that may be
  written multiple times). The verifier therefore needs two modes: `verify_ssa` (strict, including
  `Phi` checks) and `verify_loose` (dominance and types only, permitting multiple definitions).
  **`verify_loose` must first pass on the existing IR**; this is the largest single body of work in
  the design.
- **The second layer’s normalization misses defect class 2.** This is a known limitation and can
  only be covered jointly by the first and third layers; it cannot be addressed by strengthening
  normalization.
- **The third layer’s corpus differencing is sensitive to nondeterministic output.** If any `.yx`
  corpus case produces output that depends on hash iteration order or time, differencing may fail
  spuriously. Such cases must be filtered out when the baseline is established.
- **Checking snapshots into the repository creates a maintenance cost.** Whenever the IR definition
  changes, snapshots must be explicitly updated, which requires review discipline.
- **The corpus covers only the single-file path.** There is no `yaoxiang.toml` under `tests/`, and
  all 293 corpus cases take the single-file path—see the limitations described in “Existing Test
  Assets.”

> **All open questions originally listed in this section have been adjudicated.** The item-by-item
> decisions are recorded in the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) (D1–D64). **This
> document leaves no pending items.**

## See Also

- [RFC-039 Compiler Feature Routing Catalog Design](../../rfc/accepted/039-compiler-architecture.md)
  — the overarching master plan
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, the
  repository’s existing example of an “item-by-item round-trip” criterion
- `src/middle/core/tests/bytecode.rs:769-814` — a sentinel test that uses `include_str!` to read
  source code for static differential comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — bidirectional difference-set assertions plus a
  snapshot table, forcing explicit updates when a new front end is integrated
- `ir_gen.rs:248-249` — the explicit statement of the physical-adjacency contract for save/restore

# Refactoring Equivalence Criteria

> **Companion design document**. This is a companion document to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, grading of acceptance criteria, and execution phase order are covered in the main text of
> RFC-039; the role of each companion document is described in the
> [index for this directory](index.md).

## Scope and Positioning

This document defines the criteria for proving that behavior remains unchanged during refactoring.
The criteria are **graded by the category of refactoring step**—because different categories require
different strengths of equivalence: a pure move requires byte-for-byte identity, whereas SSA
conversion necessarily changes the IR shape and can only be judged behaviorally equivalent.

**This document is a prerequisite for all refactoring.** Without these criteria,
[SSA conversion](04-ssa.md) cannot be implemented safely.

This document **does not cover**: the stage contracts themselves (see `02`), the design for
converging type representations (see `03`), or the dead-code cleanup inventory (see `06`).

## Current State

### The Most Dangerous Code Is Precisely the Code with Zero Test Coverage

`src/middle/core/ir_gen.rs` (8,448 lines):

- The file contains **no `#[cfg(test)]` and no `mod tests`**
- Of the 29 tests in `src/middle/core/tests/`, `def_assign` / `local_slots` only positively pin down
  the sentinel behavior of DefId allocation and slot naming; all four assertions in `bytecode.rs`
  that mention ir_gen are **negative assertions** (“ir_gen does not construct a certain
  instruction”)
- In other words: **IR structural invariants (dominance, unique definitions, jump targets, and type
  consistency) currently have zero validation**—which is exactly what the first-layer criterion in
  this document is intended to address

This file also contains exactly three classes of defects that **produce no error when they fail**:

**Defect Class 1: Register Misalignment.** The file contains six manually written pairs of
save/restore statements, separated by more than 70 lines:

| Save Point            | Restore Point | Containing Function         |
| --------------------- | ------------- | --------------------------- |
| `ir_gen.rs:1745-1759` | `1819-1822`   | `generate_method_ir`        |
| `1858-1866`           | `2026-2029`   | `generate_function_ir`      |
| `2116`                | `2180`        | Curry intermediate function |
| `2224-2229`           | `2284-2288`   | Curry innermost function    |
| `2768-2777`           | `2820-2851`   | `generate_anon_binding_ir`  |
| `4686-4695`           | `4767-4774`   | `generate_lambda_body_ir`   |

The file itself states this contract at `ir_gen.rs:248-249`: “**It must be physically adjacent to
the `next_temp` save/restore point; otherwise the inner function’s names will leak into the outer
function**.”

The consequence of missing one restore is a `next_temp` leak and skipped temporary-value IDs. **The
IR remains internally consistent, still passes all checks, and still compiles; only the values are
wrong.** Ordinary assertion tests cannot catch this.

**Defect Class 2: Misaligned Semantic Remapping of `arg_regs`.** The six branches inside
`generate_call_expr_ir` (`7269-8014`, 747 lines) share the same `Vec<Operand>` and perform semantic
remapping:

| Line        | Remapping Semantics                       |
| ----------- | ----------------------------------------- |
| `7395`      | Namespace call: named arguments reordered |
| `7724`      | Struct construction: fields reordered     |
| `7835-7848` | Function call: named arguments reordered  |

Default-value registers are also appended along the way. **Misalignment produces no error, only
incorrect values.**

This class of error is even more dangerous because it **may also evade detection under
“canonicalized snapshots”**—if the snapshot tool normalizes temporary register numbers, as is
standard practice, then an error such as “the third argument should have used the fifth register” is
**completely identical** in the snapshot.

**Defect Class 3 (Eliminated): Silent Failure of a Span-Keyed Cross-Layer Contract.** `ReleasePlan`
was previously keyed by `Span` (produced at `layers/ownership.rs:31`), passed through
`checker.rs:1440`, and ultimately matched by `self.release_plan.get(&stmt.span)` in `ir_gen` to emit
`Instruction::Drop`; any inconsistency in how the two sides compute spans → **the Drop instruction
silently disappears, with no error**. `overload_resolutions` has the same shape. **2026-10-13
(PlanId keying):** Both contracts were changed to **structural-identity keys** based on `PlanId`
(the unique consumption entry points are `ReleasePlan::consume` / `OverloadResolutions::get`, with
reading and accounting performed in the same invocation; a non-empty set difference produces E-level
`W1090`), reducing this class of defects to zero—the implementation form and criteria are described
in [02](02-stage-contract.md) §2, “Implementation Form of Cross-Layer Contract Keys.”

> **`method_def_ordinals` is not span-keyed**: it is a `HashMap<String, usize>` (`ir_gen.rs:224`,
> with a module-unqualified key of `"Type.method"`). Its risk characteristics differ
> (definition-order or duplicate-name mismatch rather than span mismatch), and SSA conversion does
> not address it (see [04](04-ssa.md), Mechanism 3, for its disposition). Therefore, there are **2**
> span-keyed contracts (`ReleasePlan` / `overload_resolutions`).

### Existing Test Assets

The good news is that the raw materials for these criteria are sufficient:

| Asset                               | Scale                                                                                                                                                             | Can Be Used For                                                                                            |
| ----------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `tests/yaoxiang/**/*.yx`            | **293** corpus files, numbered by specification chapter (`00-smoke` … `06-compile-errors`, `99-demos`). **⚠️ All are single-file paths**—see the limitation below | End-to-end behavioral differential (**single-file side only**)                                             |
| `src/std/tests/*.yx`                | A batch of files                                                                                                                                                  | Standard-library behavioral differential                                                                   |
| `tests/integration/`                | 18 modules / 5,846 lines                                                                                                                                          | CLI end-to-end testing (of which the 27 tests in `multifile.rs` are the **only** multi-file-side coverage) |
| `src/middle/core/tests/bytecode.rs` | 1,131 lines / 24 tests, including `test_every_opcode_roundtrips_not_silently_nop` (`bytecode.rs:958`, round-tripping every opcode)                                | Bytecode-layer round trips                                                                                 |

> **⚠️ Structural limitation of corpus coverage (added 2026-10-03)**
>
> There is **no `yaoxiang.toml` anywhere under the `tests/` directory** (measured: 0). Consequently,
> all 293 corpus files take the `standalone` branch of `util/diagnostic/mod.rs:565`
> `check_files_with_diagnostics` → `check_single_file` → **`Pipeline::run` (the single-file path)**.
>
> **Consequence:** The third-layer criterion can **only validate changes to the single-file path**.
> There is currently **no corpus coverage** for the multi-file side of [`02`](02-stage-contract.md)
> (the `orchestrator`’s `check_project` / `compile_project` / `check_source_in_project` /
> `compile_embedded_module`) or for the multi-file behavior of [`03`](03-type-unification.md) /
> [`04`](04-ssa.md).
>
> **A multi-file corpus layer must be established in P2**; otherwise, “Unified Driver,” the largest
> refactoring stage, has no executable criterion. The 27 tests in `tests/integration/multifile.rs`
> are the only existing multi-file-side coverage, but they test semantic outcomes rather than
> compile-stage contracts.

**However, these assets share a common defect**: they test “input → output,” not “whether the
intermediate representation is correct.” The IR layer currently has **no criteria whatsoever**.

## Target Design

### Core Principle: Grade the Criteria by Refactoring Category

**This is the most important principle in this document.** Using a single criterion (usually “full
IR snapshot equality”) for every kind of refactoring is wrong—because some refactoring operations
**necessarily change the IR shape**.

| Refactoring Category                                                            | Criterion Type                                                                                    | Strength  | Relevant Document                                     |
| ------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------- | --------- | ----------------------------------------------------- |
| **C1 Pure Move** (splitting files, changing directories, extracting submodules) | IR canonicalized snapshot **zero-diff**                                                           | Strongest | The checker split in `02`; the lowering split in `04` |
| **C2 Orchestration Change** (staged architecture, Unified Driver)               | Identical **diagnostic sets** at each entry point + identical corpus behavior                     | Strong    | `02`                                                  |
| **C3 Type Representation Convergence**                                          | Identical diagnostic codes and messages (order may be canonicalized)                              | Strong    | `03`                                                  |
| **C4 IR Shape Change** (SSA conversion)                                         | **Behavioral equivalence** (identical execution results) + IR structural invariants               | Moderate  | `04`                                                  |
| **C5 Frontend Paradigm Change** (grammar-driven)                                | Identical AST snapshots + **identical diagnostic code+span for every entry** + identical behavior | Strong    | `05`                                                  |
| **C6 Pure Deletion**                                                            | No equivalence criterion required; only confirmation that there are no references                 | —         | `06`                                                  |

**The distinction between C1 and C4 is critical**: C1 requires byte-for-byte IR equality (any change
is a regression), whereas C4 accepts that the IR will change and instead requires “identical program
behavior + IRs that satisfy invariants.”

> **⚠️ C5′ Explicitly Does Not Exist**
>
> Diagnostic requirements in the error-recovery dimension are **not relaxed**: the set of
> synchronization points in `ParserState::synchronize()` and the `Expr::Error` / `StmtKind::Error`
> placeholders jointly determine each diagnostic’s code and span. Changes to the grammar surface or
> precedence table that touch these contracts must preserve them entry by entry. Failure to do so is
> an implementation defect and **does not constitute grounds for relaxing the criteria**.
>
> If testing reveals that a change cannot preserve the existing diagnostics, the correct action is
> to **report the finding accurately and reassess the proposal** (including “maintain the status
> quo”), **not to modify the criteria**.

### Three-Layer Criteria

#### Layer 1: IR Static Verifier (Covers All Categories)

Provide `verify(ir: &ModuleIR) -> Result<(), IrError>` in `src/middle/ir/verify.rs`. It is much
stronger than snapshots because it checks **semantic invariants** rather than a concrete shape.

| Invariant                                                                          | Defects Caught                                                                                                                      | Typical Cause                                                 |
| ---------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| **Use-before-def dominance**                                                       | Every `Operand::Local(n)` that is read must have a definition path in the CFG that dominates the current point                      | Register misalignment, omitted restore                        |
| **Unique value definition** (only in SSA form)                                     | Every SSA value must have exactly one definition point; merge points must have a `Phi`                                              | Correctness of SSA conversion itself                          |
| **Phi consistency**                                                                | The number of `Phi` inputs must equal the number of corresponding predecessor basic blocks, and every input type must be consistent | Omitted predecessor, type mismatch                            |
| **Jump target exists**                                                             | The label of every jump must exist in `blocks`                                                                                      | Translation error in `rebase_jump_targets` (`ir_gen.rs:1337`) |
| **Global slot bounds**                                                             | `i < globals.len()` for `Operand::Global(i)`                                                                                        | Slot allocation error                                         |
| **Type consistency**                                                               | The `MonoType` of an instruction’s `dst` and `src` must be compatible                                                               | Bridging type-representation errors                           |
| **Inner isolation** (corresponding to the explicit promise at `ir_gen.rs:248-249`) | Function A’s `cur_locals` must not contain temporary names from function B                                                          | The six save/restore contracts                                |

**The verifier must exist before SSA conversion**, and it must **first pass on the current (non-SSA)
IR**—otherwise, it cannot be used to prove equivalence before and after the transformation.

#### Layer 2: Canonicalized IR Snapshots (Covers C1/C3/C5)

IR snapshots must be **canonicalized**; otherwise, any change to a register number will cause the
full diff to fail:

| Canonicalization Item          | Rule                                                                                                                                                                                                                                                                                                                                                                                                                      |
| ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Strip `Span`                   | Set every span field to a sentinel value. **This is the item that actually holds**: previously, the `type_decl` line printed the Debug text of the type-declaration carrier `ast::Type`, and measurement showed that **100% of span leakage in IR snapshots came from that line** (96 lines / 69 files); after the carrier was replaced with an IR-native narrowed shape, spans no longer appear anywhere in the snapshot |
| Rename temporary values        | Rename them to `%0 %1 %2 ...` in order of first appearance, **preserving the definition-use topological order**                                                                                                                                                                                                                                                                                                           |
| Relative global slot numbering | Renumber them by order of first appearance within the module                                                                                                                                                                                                                                                                                                                                                              |
| Sort predecessors              | Sort `Phi` inputs by predecessor label (`successors` has not been included in snapshot rendering since 7b.3; after 7b.4, slots are reshaped by the allocator)                                                                                                                                                                                                                                                             |
| Sort struct fields             | Sort only when field names are known (construction order is semantic and must not be sorted)                                                                                                                                                                                                                                                                                                                              |

**The canonicalization tool’s output must be checked in** (`src/middle/ir/tests/snapshots/`),
updated explicitly when IR definitions change, and the diff reviewed manually during each update.

**Known limitation (must be stated)**: Canonicalization erases the information about “which register
the Nth argument used,” so **the second layer alone is insufficient to cover Defect Class 2**.
During the C1 phase, the safety of `arg_regs` remapping must be guaranteed jointly by the first
layer’s dominance checks and corpus behavioral differentials.

#### Layer 3: End-to-End Corpus Differential (Covers C2/C4/C5)

Run all **293** `.yx` files under `tests/yaoxiang/` plus `src/std/tests/*.yx` once before and once
after the change, then compare:

| Comparison Target      | Normalization Rule                                                                                                                          |
| ---------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Diagnostic list        | Sort by `(code, span.file, span.line)`; **message text is not part of the comparison** (type-representation convergence may change wording) |
| Exit code              | Compare directly                                                                                                                            |
| Runtime stdout/stderr  | Compare after sorting                                                                                                                       |
| `dump_bytecode` output | Compare only during the C1/C2 stages (bytecode changes with the IR)                                                                         |

**Behavioral differential coverage during the C4 (SSA conversion) stage must include**:
ref/borrow/move ownership transfers, closure captures, currying (`generate_curry_*`), spawn and
iterator for, sum-type pattern matching, existential coercion points, `?` / Try propagation, method
overloads (`overload_resolutions` span keying), and the Drop sequence for refinement constraints
(`ReleasePlan`).

**Performance baseline**: The corpus differential guarantees “identical behavior,” not “identical
elapsed time.” While establishing the differential baseline in P2, use the `criterion` dependency
already present in dev-dependencies to establish and check in 2–3 smoke benchmarks (full-corpus
compilation time / typical-program interpretation throughput / CLI cold startup) as performance
criteria for subsequent pipeline changes—removing slot reuse, expanding a `Phi` into a chain of
`Move`s, and adding a Driver indirection layer may all affect elapsed time, and without a baseline,
no one will catch the regressions.

### Dedicated Criteria for Fixing Correctness Vulnerabilities

The vulnerability that [`02`](02-stage-contract.md) is intended to fix requires an **independent
criterion** and must not be mixed into the three layers above:

```rust
#[test]
fn test_multifile_proof_obligation_not_dropped() {
    // The same source containing x: Sorted(3) must produce equal diagnostic sets via the single-file and multi-file paths
    let single = compile_via_pipeline(SOURCE);
    let multi  = compile_via_orchestrator(PROJECT, SOURCE);
    assert_eq!(norm_diagnostics(single), norm_diagnostics(multi));
}
```

**This test must first be written to fail** (red), confirming that it catches the existing
vulnerability, before the fix begins. If it unexpectedly passes, the vulnerability analysis must be
reviewed again.

Similar criteria (accompanying [`02`](02-stage-contract.md)):

| Test                                 | Assertion                                                                                                                                  | Defect Prevented                                                                                                                               |
| ------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_program_stage_coverage`        | Every `Program::stages()` ⊆ `Stage::ALL` and equals the expected array                                                                     | A stage being omitted in the future                                                                                                            |
| `test_no_silent_pass_on_unproven`    | `ProofResult::Unproven` must produce a diagnostic in every mode                                                                            | The three `extend` branches in `checker/refinement.rs` (formerly `checker.rs:5179/5318/5448`)                                                  |
| `test_release_plan_spans_consumed`   | The `PlanId` set produced by ownership ⊆ the set consumed by IR construction (**settled by structural identity, with no allowlist**)       | `ReleasePlan` span keys silently dropping `Drop` (historical form; after key migration, the consumption ledger + `W1090` provide the fallback) |
| `test_overload_resolutions_consumed` | Per corpus file: the overload-resolution output set ⊆ the consumed set, and the evidence floor is `examined ≥ 1` / actually consumed `≥ 2` | Resolution entries being silently dropped (a silent incorrect answer caused by falling back to the default binding)                            |
| `test_obligations_drained`           | CI fails whenever any `Obligations` field has no consumption point anywhere in the repository                                              | The entire class of this kind of defect                                                                                                        |

### Triage Criteria for Semantic Corrections

RFC-039’s refactoring contract is **tiered equivalence (C1–C6) + a dedicated semantic-correction
channel** (P3 / P3.5 + the semantic-correction channel). The constraints “C5′ does not exist” and
“no relaxation of any kind” govern the **strength of the criteria**, not a requirement to preserve
incorrect semantics exactly. There is only one **decidable entry criterion**:

> **Question: Does the old behavior match the explicitly written specification?** (Criterion =
> whether an RFC/SPEC section can be cited and a minimal counterexample provided)

- **A section can be cited**: The old behavior violates a clause—it should have reported an error
  but did not / should have passed but did not / silently produced an incorrect result—and the
  counterexample is reproducible ⇒ **A/B/C may be fixed alongside the refactoring**.
- **No section can be cited** (the specification is silent or ambiguous, or the old behavior was
  already compliant) ⇒ **D/E/F require user adjudication first**.

**“Success” is not determined by whether the compiler accepts the program**: A program that the
compiler mistakenly accepts does not count as success—the acceptance itself is the defect to be
fixed. Recording it as success amounts to making the rules protect a defect.

**All five A/B/C requirements are indispensable**:

1. **Red first, then green**—The red criterion must already exist and currently be red (a self-check
   item in [HOWTO](../HOWTO.md)). “Green first, then red” does not qualify: without a red criterion,
   it is impossible afterward to distinguish a “fix” from a “regression.”
2. **Do not change the externally observable behavior of programs that originally complied with the
   specification**—A program that was previously compliant and able to run correctly must not become
   a failure because of this change, and its existing diagnostics (code / wording / exit code) must
   not change. It is **permitted** for a path that previously violated the specification to fail or
   become more conspicuous (previously no diagnostic → adding a W/E code or increasing severity is
   permitted)—that is precisely the correction itself.
3. **Register in the same commit**—**Correct the affected main text in place** (the main text
   describes only the status quo; the before-and-after correction diff and red→green evidence are
   retained with the commit message/recording) + the PR mandatory block’s “Error Type” line.
4. **Regenerate the baseline in the same commit + manually review the diff** (IR snapshot / corpus
   differential). The classification is **not** grounds for exempting this review.
5. **Clause + counterexample**—The commit message and the PR’s “Error Type” line must state the
   **section number** in the RFC/SPEC and the **minimal counterexample** for the behavior (a
   compilable source segment or a command and its output). If this cannot be provided ⇒ the change
   must not be handled as A/B/C and must fall back to D/E/F.

| Class                                               | Criterion                                                                                       | Typical Form                                                                                                                                                                                                             | Precedent                                    |
| --------------------------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------- |
| **A Silent Failure**                                | An error that should have been reported is swallowed                                            | Empty `Unproven` branch, silently missing solver, `unwrap_or_default` degradation                                                                                                                                        | 3.3 / 3.4.1 (W1063) / 3.4.2 (W1081)          |
| **B Silent Mismatch**                               | Key mismatch / choosing one of two parallel representations / span-keyed misalignment           | Span key silently dropping Drop, two representations of the same concept                                                                                                                                                 | 3.4.5 / PlanId keying / visibility narrowing |
| **C Undefined Behavior and Uncontrolled Resources** | Crash, stack overflow, uninitialized slot, bytecode version mismatch, silently incorrect result | Pathological generic recursion (compile-time stack overflow), two hardcoded discards at `.42` (the third is a false positive caused by a dead field), bare-name ambiguity randomly dispatched to the wrong value (3.8.2) | 3.4.8 ①/② / `.42` data fidelity              |

**If no clause can be cited, or the old behavior was already compliant and the current behavior is
to change → D/E/F still require user adjudication first** (see “When Requesting User Adjudication
(Mandatory)” in the repository-root `AGENTS.md`):

| Class                         | Criterion                                                                                                     | Example                                                        |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| **D User-Visible Semantics**  | External surface of added/removed/changed diagnostic codes, external error text, module semantics, exit codes | Declaration-driven cross-check / LSP semantic index / RFC-029g |
| **E External Contract Table** | The error-code table, opcode table, type table, or stage-entry table itself                                   | Error-code table / opcode table / type table / stage table     |
| **F RFC Design Change**       | Metatype universe, new E codes, wholesale removal of syntax                                                   | Bare type term / RFC-033 / RFC-029g                            |

**An unwritten specification ≠ a violated specification**: Whenever the specification is silent or
ambiguous, fall back to D/E/F—“I think this is more correct” is not an entry criterion.

**Primary-error attribution**: A change is classified by its **primary error type**; behavioral
changes incidentally included in the minimal change set for the same root cause may simply be listed
separately on the PR’s “D3 Patch Determination” line (precedent: 3.4.8 ① has a primary Class C
error, with three incidental asymmetric Class A defects).

**Relationship to C1/C2**: A/B/C changes **must not** be declared C1 (byte-for-byte invariance) or
C2 (identical diagnostic sets)—the definitions of those two classes are precisely behavioral
invariance. Incidental fixes must be declared under the corresponding category among C3/C4/C6.

**Why not use a thematic allowlist**: [08](08-maintenance-mechanism.md) already states that “the
exemption count itself enters the gate report,” and the list will grow; cases of “one primary
class + incidental fixes” inevitably fall on the boundary. The entry criterion is boolean and
decidable.

### Regression Gate

Add the following CI checks (consistent with the existing conventions in `scripts/ci/`):

| Check                                           | Trigger                                                                    | Failure Condition                                                                                                                                 |
| ----------------------------------------------- | -------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `check-snapshot-drift.sh`                       | C1/C3/C5 changes                                                           | The snapshot files have a diff, but the commit message does not contain the `snapshot-update` marker                                              |
| ~~`check-ir-verifier.sh`~~ (retired 2026-12-02) | All IR changes                                                             | The criterion is now handled by `test_verify_loose_corpus_green` in the test suite (`cargo test --lib` runs it); the duplicate script was retired |
| `check-corpus-parity.py`                        | C2/C4/C5 changes                                                           | The corpus differential is non-empty                                                                                                              |
| ~~`check-stage-contract.py`~~ (not to be built) | All                                                                        | The criterion is handled by the Rust test in `src/driver/tests/stage.rs`; no standalone script is provided                                        |
| `check-perf-regression.sh`                      | Changes affecting the compilation pipeline or execution path (P4/P6/P7/P8) | The performance baseline regresses by >10%, and the PR contains no explanation                                                                    |

### Binding to Each Companion Document

| Document                                                                       | Must Exist First                                                           | Criterion Strength             |
| ------------------------------------------------------------------------------ | -------------------------------------------------------------------------- | ------------------------------ |
| [02-stage-contract.md](02-stage-contract.md) (staged architecture)             | The vulnerability criterion in this document (red first)                   | C2: identical diagnostic sets  |
| [03-type-unification.md](03-type-unification.md) (type representation)         | The type-consistency invariant from the first-layer verifier               | C3: identical diagnostic codes |
| [04-ssa.md](04-ssa.md) (SSA conversion)                                        | **All three layers**, and the verifier must first pass on the non-SSA form | C4: behavioral equivalence     |
| [05-frontend-paradigm.md](05-frontend-paradigm.md) (frontend generatorization) | AST snapshots + diagnostic criteria                                        | C5: all three used             |
| [06-cleanup-inventory.md](06-cleanup-inventory.md) (pure deletion)             | Reference scan                                                             | None                           |

## Key Decisions and Rationale

**Tiering rather than a single criterion.** Using “full IR snapshot equality” as the criterion for
SSA conversion (C4) would fail outright, tempting the team to relax the criteria; tiering ensures
that each step uses a criterion it can withstand. At the same time, the first-layer verifier covers
dominance checks, turning errors that cannot be tested into invariants that can be tested—this is
something snapshots cannot do. The criterion assets are checked in and evolve with the code; they
are not a one-time investment.

### Rejected Directions

- **Using only end-to-end corpus differentials**—Defect Classes 1/2/3 are precisely those in which
  “the program still runs to completion in some way,” so end-to-end differentials are insensitive to
  them. The SSA stage is especially dangerous: a skipped register number may affect only performance
  rather than output, while a Drop lost through a span mismatch **manifests only for particular
  inputs**, which the corpus may not cover.
- **Using only IR snapshots**—Snapshots are inherently immune to Defect Class 2 (see the
  “Canonicalization” section), and they fail completely during the C4 stage.
- **Using only property-based testing** (`proptest` is already in the dependencies)—Random programs
  have difficulty covering ownership, existential, and refinement paths that require particular
  shapes to trigger. **However, it can serve as a supplement**: for the first class (simple
  expressions/arithmetic), it provides better coverage than fixed corpora; it is recommended for
  introduction as a C4-stage supplementary criterion after the corpus differential is stable.
- **Refactoring first and adding tests later**—This project has already encountered this pitfall.
  The 8 orphan test trees recorded in [`06-cleanup-inventory.md`](06-cleanup-inventory.md) (1,005
  lines / 78 tests that have never run) are the product of creating directories before wiring
  failed. The criteria must precede the refactoring.

## Known Limitations and Risks

- **The first-layer verifier requires SSA lookahead information**. In the non-SSA form, the concept
  of a “unique definition point” does not exist (`Operand::Local(n)` points to a slot that may be
  written multiple times). The verifier therefore needs two modes: `verify_ssa` (strict, including
  Phi checks) and `verify_loose` (dominance and types only, allowing multiple definitions).
  **`verify_loose` must first pass on the existing IR**; this is the largest single item of work in
  this design.
- **The second layer’s canonicalization misses Defect Class 2**. This is a known limitation that can
  only be addressed jointly by the first and third layers, not by strengthening canonicalization.
- **The third layer’s corpus differential is sensitive to nondeterministic output**. If the `.yx`
  corpus contains output that depends on hash iteration order or time, the differential will produce
  false failures. Such corpus files must be identified when establishing the baseline.
- **Checking snapshots into the repository introduces maintenance overhead**. Whenever the IR
  definition changes, snapshots must be explicitly updated, which requires review discipline.
- **The corpus covers only the single-file path**. There is no `yaoxiang.toml` under `tests/`, and
  all 293 corpus files use the single-file path—see the limitation under “Existing Test Assets.”

>

## See Also

- [RFC-039 Compiler Feature Routing Directory Design](../../rfc/accepted/039-compiler-architecture.md)
  — Higher-level master document
- `src/middle/core/tests/bytecode.rs:958` — `test_every_opcode_roundtrips_not_silently_nop`, an
  existing “item-by-item round trip” criterion example in this repository
- `src/middle/core/tests/bytecode.rs:769-814` — A sentinel test that uses `include_str!` to read
  source code for static comparison
- `src/middle/core/tests/bytecode.rs:1073-1131` — Bidirectional set-difference assertions + snapshot
  table, forcing an explicit update whenever a new frontend is integrated
- `ir_gen.rs:248-249` — Explicit statement of the physical-adjacency save/restore contract

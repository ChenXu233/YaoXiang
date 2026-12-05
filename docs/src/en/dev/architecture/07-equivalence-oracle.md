# Equivalence Criteria

> This document defines “how to prove that a change has broken nothing.” The criteria are
> **executable checks**, not verbal assurances. The four-layer model and phase contracts are
> described in [RFC-039](../../rfc/accepted/039-compiler-architecture.md); see [04](04-ssa.md) for
> the IR structure.

## Classification

| Category | Change                                                                         | Criteria                                                                 |
| -------- | ------------------------------------------------------------------------------ | ------------------------------------------------------------------------ |
| C1       | Pure relocation (splitting files, changing directories, extracting submodules) | Zero diff in the normalized IR snapshot                                  |
| C2       | Orchestration changes (introducing phases, unifying the Driver)                | Unchanged diagnostic set at each entry point + unchanged corpus behavior |
| C3       | Type representation convergence                                                | Same diagnostic codes and messages (order may be normalized)             |
| C4       | IR shape changes (SSA conversion)                                              | Behavioral equivalence + IR structural invariants                        |
| C5       | Front-end paradigm changes                                                     | AST snapshot + diagnostic code/span + behavior; all three must be used   |
| C6       | Pure deletion                                                                  | Confirm there are no references; no equivalence criterion                |

Select criteria based on the **layers actually touched** by the change, not its size; when a change
spans multiple layers, take the union.

## Three-Layer Criteria

1. **IR Static Verifier** (`src/middle/ir/verify.rs`)
   - `verify_loose`: Must pass on existing IR, with no exemptions.
   - `verify_ssa`: Strict SSA mode.
   - Checks: single definition, dominance, `Phi` predecessor consistency, jump targets, slot bounds,
     type consistency, and inner isolation.

2. **Normalized IR Snapshot** (`src/middle/ir/tests/snapshots/`)
   - Normalization: strip `Span`, rename temporaries in order of appearance, relativize global
     slots, and sort predecessors.
   - Check snapshots into the repository; updates must have their diffs manually reviewed.

3. **End-to-End Corpus Diff** (`tests/baselines/corpus-parity.jsonl`)
   - Compare the diagnostic list, exit code, stdout, and stderr item by item.
   - Cover both single-file and multi-file corpus cases; every new corpus case must be added to the
     baseline.

## Semantic Correction Triage

Equivalence criteria only prove “behavior is unchanged.” When behavior needs to **change**, follow
the semantic correction triage process. The entry criterion is “whether the old behavior is
consistent with the written provisions,” not “whether the compiler previously accepted it.”

The **A/B/C categories** may be corrected alongside the change, and all five requirements are
mandatory:

1. A failing criterion must exist first and must currently fail.
2. Programs that previously conformed to the specification must retain the same externally
   observable behavior (diagnostic code, wording, and exit code); a path that previously violated
   the specification beginning to fail or produce a more explicit error is itself the correction.
3. Correct the affected prose in place in the same commit (the prose must describe only the current
   state), and mark it in the PR’s “Error Type” row.
4. Regenerate the baseline in the same commit and manually review the diff.
5. In the commit message and PR, identify the **section number** in the RFC/SPEC and the **minimal
   counterexample** for the behavior.

The **D/E/F categories**—D: user-visible semantics, E: external contract tables, F: RFC-level design
changes—require user adjudication first. Whenever the specification is silent or ambiguous, always
fall back to D/E/F; “I think it is more correct” is not an entry criterion.

Classify each change by its primary error type; list incidental behavioral changes within the same
root cause separately in the PR’s “D3 Patch Classification” row.

## Regression Gates

| Gate                          | Purpose                                                                         |
| ----------------------------- | ------------------------------------------------------------------------------- |
| `verify_loose` / `verify_ssa` | IR structure and SSA invariants                                                 |
| Snapshot comparison           | Zero drift in IR text                                                           |
| Corpus diff                   | Zero drift in diagnostics/exit code/stdout/stderr                               |
| Direct-drive tests            | The producer and consumer of every mechanism are exercised at real entry points |
| `check-obligations.py`        | Delivery of obligation fields is consistent with actual consumption             |

Baseline regeneration command:

```bash
UPDATE_SNAPSHOTS=1 cargo test --lib snapshot -- --ignored
cargo run --quiet --example corpus_probe > tests/baselines/corpus-parity.jsonl
```

Baseline changes must be committed in the same commit; what you review is the diff, not whether “the
gates are green.”

## Two Rules

- **Criteria before refactoring**: Establish a failing criterion before touching the implementation;
  “green, then red” cannot distinguish a fix from a regression.
- **Do not relax criteria to obtain a green result**: A criterion that is not green indicates an
  implementation defect; report it faithfully. Do not delete tests, add whitelist entries, or grant
  exemptions. If it cannot be done, then it cannot be done.

---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the Three Gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Preparatory material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **Three Gates (Clause / History / Proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a re-runnable per-item decision table. A
40-item sample audit of the Clause Gate measured the proportion of tests that “cited a clause but
could not support the assertion” and led to the **tightening of the criteria**. That audit was
rescinded and deleted in 0.6-19. **Neither this page nor the generator itself modifies tests; they
are read-only with respect to tests.** Test retirement is performed in batches (one commit per
batch, revertible as a whole), and the results are recorded in the batch-retirement subsections
below and in commit messages.

Outputs:

| Output                              | Purpose                                                                             |
| ----------------------------------- | ----------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-item decision table (2830 rows plus header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (re-runnable, supports `--check` and `--selftest`)                        |

## Criteria

### Scanning Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root-package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2830** (352 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                 | Meaning of a Match                                         |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------- |
| Clause Gate (tightened in 0.6-10) | A **verifiable clause reference** appears in the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); for files under `src/**/tests/`, the parent `mod.rs` is considered as well                                                                                                                                                                                        | The test maps to an identifiable clause                    |
| History Gate                      | The test body, function doc comment, or **file header** (`//! 回归背景：issue #226`, for example) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                              | The test pins down an incident that actually occurred      |
| Proof Gate                        | **Cannot be judged mechanically** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails the first two gates is classified as “pending judgment,” never automatically as “passes neither.” The sole exception is a body with **no assertions at all** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending judgment” or “no assertions” can be assigned |

Rationale for tightening: the Clause Gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, resulting in 2403 entries being classified as “Keep.” The 40-item stratified
sample in 0.6-10 found that **half of the citations could not support their assertions** (50%
miscitation rate, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning the
rule of keeping a test based on a single citation**. After tightening, only section-number forms are
recognized, and **having a citation still does not mean that the citation supports the
assertion**—all clause citations advance only to “Pending Verification.” (The sample audit was
rescinded and deleted in 0.6-19: as the audit pool shrank with test retirement, 38 entries from the
original sample no longer existed, and `--check` consistently reported “missing 38, extra 38.” The
conclusion is retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository’s convention is to write “回归背景：issue #N”
at the beginning of a file without repeating it in individual test comments. Looking only at each
test’s own comments would miss the history of entire files (measured: 7 entries at the test’s own
radius versus 291 at the file-header radius).

### Categories That Are Never Retired

The following tests are **always “Keep”** and never enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and project-shape tests under `tests/project-corpus/**`
  (behavioral criterion surfaces);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and crossing process boundaries);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                       |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two possibilities: History Gate or Proof Gate (spec-shaped criterion surface / status-anchor name)                                                                       |
| Pending Verification | A clause was cited (with a section number, or a whole RFC without one), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement Candidate | Neither gate passes, and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the Proof Gate still requires manual review     |
| Pending Judgment     | Neither gate passes, but strong assertions are present; the machine reaches no conclusion                                                                                     |

## Distribution (Regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                    | Count    |
| ----------------------------------------------------------------------- | -------- |
| Clause (has a verifiable reference)                                     | 1068     |
| History                                                                 | 603      |
| Proof (spec-shaped criterion surface / status anchor)                   | 582      |
| Pending Judgment (neither gate passes; Proof Gate awaits manual review) | 571      |
| Passes Neither (no assertions anywhere in the body)                     | 6        |
| **Total**                                                               | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1185** | 737 (+448)                        |
| Pending Verification | 1349     | 1054 (+295)                       |
| Pending Judgment     | 237      | 203 (+34)                         |
| Retirement Candidate | 59       | 61 (−2)                           |
| **Total**            | **2830** | 2055 (+775)                       |

Keep breakdown: 1185 = Proof Gate 582 (525 spec-shaped criterion surfaces + 57 status anchors) +
History Gate 603. File-level figures: among 352 test files, the **Clause Gate** covers **129**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): compared with the
baseline table before 4.9.11 (2811 entries), 19 entries were added (P0-a/S2/S3 representation-layer
guards, four genuine hkt criteria, and P3 criteria for phantom arguments, conflict sets, ignored
fields, etc.), and 0 were removed. Renamed tests are recalculated under the same name. There are
2830 rows, with each key recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2830 rows, matching
the current tree key by key (`--check` exits with 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Keep structure**: 737 = Proof Gate 424 (390 spec-shaped criterion surfaces + 34 status anchors)
   - History Gate 313. Of the 2897 entries, the 2121 that had previously been kept “based on a
     single citation” now fall under Pending Verification (after the 0.6-19 sample-audit rescission,
     the 9 entries previously classified as “audit-confirmed genuine support” also fall under
     Pending Verification—there is no longer an “audit-confirmed” tier for clause citations).
2. **History Gate 47 → 313**: these are not new history cases but **label realignment**. In 0.6-9,
   an entry that matched both the Clause and History Gates was recorded under the Clause Gate. After
   tightening, a Clause Gate match no longer automatically yielded Keep, so these entries had to be
   caught by the History Gate and their counts were folded into that category. The total number kept
   therefore remained unchanged (these tests were also kept under 0.6-9).

File-level figures at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion matched 221).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey figures form the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 Survey                  | This Census                                                                                                        | Reason for the Difference                                                                                                                                                                                                                                                                   |
| ------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                               | 2 entries were added after 0.6-2 (regression tests for the check semantics of E3005 and E3022), then 21 no-assertion tests were removed by the first batch, 11 weak-assertion tests by the second batch, 2 by the third batch, 1 by the fourth batch, and 1353 by the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                                | The fifth batch removed 11 entire files                                                                                                                                                                                                                                                     |
| Clause Gate                     | 227 files (77%)               | 136 files after tightening; 808 entries                                                                            | The criterion was tightened from “a keyword appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and after the 0.6-19 sample-audit rescission another 9 entries moved from “Keep” to “Pending Verification”           |
| History signals                 | 442 entries / 148 files       | 313 entries within the gate; three radii: test itself 7 / file header 291 (38 files) / entire file 1218 (79 files) | The 148 files in the 0.6-2 survey covered a broader range than this census’s entire-file radius of 79 files and used a broader vocabulary/scope; this census strictly follows the four signals defined by the gate criteria                                                                 |
| Strong characterization signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                       | Characterization is not one of the Three Gates; incorporating it into retirement conclusions would exceed the gates’ authority                                                                                                                                                              |
| Weak assertions                 | 473 (14%)                     | See the “assertion summary” column in the TSV                                                                      | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; this census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                          |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The Clause Gate had previously been substantially overstated**: under the old criterion, 2403
   entries were classified as “Clause/Keep,” and the sample measurement found a 50% miscitation rate
   (95% interval 35%–65%)—citing a clause and having that citation support an assertion are two
   different things, but the old criteria treated them as the same. (The sample audit was rescinded
   and deleted in 0.6-19; its conclusion was retained. See “Rescission of the Sample Audit” below
   for the reason for deletion.)
2. **After tightening, approximately 1202 entries genuinely had clause support** (range 846–1557).
   The rest either await verification or should be decided through the History or Proof Gate.
3. **The retirement surface was unrelated to clause miscitation**: the 136 candidates had no clause
   basis (no assertions/weak assertions). The first batch retired 21 entries, the second retired 11,
   the generator fix added 1, the third batch removed 2, the 0.6-15 criteria correction removed 3,
   the redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed 1353
   (using the mechanical rule “for the same symbol and result category, keep only the strongest
   entry”), leaving 61 candidates. The fifth batch’s retirements by gate were: Clause 902 · Pending
   Judgment 428 · Proof 23 · History 0 · Passes Neither 0—**not a single History Gate or
   zero-assertion entry was removed**.
4. **The History Gate was the largest legitimate source of Keep decisions** (313 entries): it
   demonstrates that “pinning down a real incident” is more reliable than “copying a sentence from
   an RFC.”

## First Retirement Batch (Executed 2026-11-06)

**First batch: of the 26 “no assertions” tests in `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = **all Three Gates fail** under
Part Seven of coding-rules: no Clause Gate, no History Gate, and no assertions anywhere in the
body). The per-item decisions and “same-slot coverage” are provided by the 0.6-11a decision table
(21 removed / 5 kept); this page does not repeat the reasons and records only the execution result.

- **21 entries retired** (`normalizer.rs`: 2 + `reducer.rs`: 19): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 entries kept** (the decision table could not identify replacement coverage, so they were kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were kept** (a single directory cluster = the pratt prefix-parsing module;
criterion = **all Three Gates fail** under Part Seven of coding-rules: no Clause Gate, no History
Gate, and the body contains only weak assertions such as `is_some()` / `is_none()`—neither locking
binding power nor locking the parse result).

The difference from the first batch must be made explicit: these tests **do contain assertions**;
they are not empty tests. The reason for retirement is “all Three Gates fail + zero criterion
increment,” not “no assertions.” Every entry classified for deletion identifies a **unit-level
replacement test in the same module**.

- **11 entries retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (locking the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 entries kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are recorded in the commit message (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the Proof Gate applies** (the
  first three, together with `test_prefix_info_at` and `test_prefix_info_eof`, are the **only
  unit-level** observation points for their corresponding facts, and no second unit test in the
  repository observes them), and **the History Gate applies** (`break_removed` / `continue_removed`
  name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals — fixed.**

The old implementation found function bodies by balancing braces without distinguishing real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so the balance was skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “assertion summary”
to pick up the rest of the file (`matchesx11 assertx24 …`) and thus be placed in the “Pending
Judgment” bucket rather than “Retirement Candidate”—**an incorrect bucket**.

The fix adds `mask_noncode`, which first replaces the contents of string literals / character
literals / line comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines as-is, so line numbers and line counts remain
unchanged), then balances the braces. **The mask is used only to locate function-body boundaries**;
assertion statistics and the History Gate still read the original source, and the criteria
themselves have not been loosened. `--selftest` gained four cases (paired/unpaired braces in
ordinary strings, braces in raw strings and block comments, and braces in character literals), each
followed by a sentinel test—the old implementation found the wrong boundary in all four cases, while
the new implementation finds the correct one.

### Tests Affected by the Same Bug: 11 Entries

Counting method: for each file and test, compare the **function-body boundaries before and after the
fix** (the old implementation balanced literals directly; the new implementation balances them after
masking). Any entry with different boundaries was affected. Among all 3413 tests in the repository,
the old implementation found the wrong boundary for **11** entries:

| File                                                   | Count |
| ------------------------------------------------------ | ----- |
| `src/frontend/core/lexer/tests/fstring.rs`             | 3     |
| `src/formatter/handlers/tests/expr.rs`                 | 2     |
| `src/driver/tests/manifest_error.rs`                   | 1     |
| `src/frontend/core/lexer/tests/literals.rs`            | 1     |
| `src/frontend/core/parser/pratt/tests/nud.rs`          | 1     |
| `src/frontend/core/parser/statements/tests/imports.rs` | 1     |
| `src/frontend/core/parser/statements/tests/types.rs`   | 1     |
| `src/frontend/core/parser/tests/expressions.rs`        | 1     |

### Bucket Differences Before and After the Fix: 2 Entries

For the other 9 entries, **8 affected only the “assertion summary” column** (their buckets did not
change), and **1 did not even change its summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, and that line contains no assertion keyword).
The 8 changed summaries are listed individually in the commit message.

| Test Name                   | File                                          | Old Bucket                          | New Bucket                                  | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending Judgment / Pending Judgment | Pending Judgment / **Retirement Candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; neither the file header nor the function body contains a § section number or an issue/regression/defect/incident ⇒ neither the Clause Gate nor the History Gate passes, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement Candidate (a candidate is not a verdict; the Proof Gate still requires manual review)                                        |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending Verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” incorrectly triggering the History Gate; the real function body contains no such wording ⇒ the History Gate no longer applies; the file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the Clause Gate matches, but the reference has not been confirmed by the sample audit ⇒ Pending Verification |

The distribution changes accordingly: Clause 1713 → 1714 · History 314 → 313 · Keep 776 → 775 ·
Pending Verification 2121 → 2122 · Pending Judgment 412 → 411 · Retirement Candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not the tests.

## Third Retirement Batch (Executed 2026-11-07)

**Third batch: of the 5 Retirement Candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept after per-item review.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = **all Three Gates fail** under Part Seven
of coding-rules.)

This batch retains the **Keep criteria** established by the previous batch: a unit-level observation
point can only be replaced by another **unit test**; corpus and integration tests belong to the
process-boundary layer and cannot replace unit-level observation points.

- **2 entries retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its body is **literally identical** to
    `test_global_slot_store_then_load_roundtrip` in the same file (after comments are removed, only
    the function names differ): both use `run_fixture()` + `assert_slot_is_42(&interp)`. Its doc
    comment claims to verify that “the `execute_module` entry path returns non-Void,” but the body
    never observes the return value from `execute_module` (`run_fixture` discards it with
    `.expect(...)`)—the claimed intent is not implemented, so the body is pure duplication ⇒ zero
    criterion increment. Replacement coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this entry). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” use
    the same path in `SymbolScopeManager::lookup` (walk each layer’s `scope.get(name)`, returning
    `None` when not found) ⇒ this entry adds zero coverage. Replacement coverage =
    `test_scope_nesting`.
- **3 entries kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that “does
    not go through serialization to connect directly to execution” (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent
    overflow checks that do not cover this function; no second test case in the repository makes
    `to_reg` overflow). `is_err()` is a discriminating assertion (removing the guard would make the
    test fail), not merely a proof that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found by This Batch (**Fixed in 0.6-15**, see “Generator Criteria Correction” below)

The census’s recognition of “delegated assertions” used `\b(assert|check)[A-Za-z_]*\s*\(`, which
**could not match helper names containing digits**: because `[A-Za-z_]*` excludes digits, calls such
as `assert_slot_is_42(&interp)` were not recognized as assertions, and 2 of the 5 candidates in this
batch were consequently misclassified as “no assertions anywhere in the body.”

After reviewing all 15 repository-wide “Passes Neither” entries (broadening helper names to include
digits and additionally recognizing the `match` + `panic!` form), **4 in fact had assertions**—3
used the numeric helper above (`assert_slot_is_42`), and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The remaining 11 genuinely contained no
assertions.

**Taking these 4 directly from the machine’s “Passes Neither” category would wrongly delete tests
with criteria**—per-item human review in this batch prevented that; the generator-side fix is
described in “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **does not delete any test** (the repository-wide `#[test]` count
remains 3411); it only changes how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as having “no assertions anywhere in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is in
   one of the match arms, and no `assert!` macro is visible lexically (test-specification rule 6.1
   requires `assert!(matches!(...))`, but existing code contains this form). Recognition method:
   scan the expression from the `match` keyword to the first `{`, then determine the block boundary
   by **balancing braces**; the form counts only if `panic!(` appears inside the block. **The
   decision is made on masked lines**—braces in strings and comments do not participate in
   balancing, and `panic!` in comments is not treated as an assertion.

### Bucket Differences: 3 Entries (the gate and disposition changed)

| Test Name                                           | File                                           | Old Bucket                            | New Bucket                          | Basis                                                                                                                                                                                                                                                           |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Passes Neither / Retirement Candidate | Pending Judgment / Pending Judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its discriminating power |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Passes Neither / Retirement Candidate | Pending Judgment / Pending Judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                        |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Passes Neither / Retirement Candidate | Pending Judgment / Pending Judgment | The same applies (the serialization-roundtrip entry)                                                                                                                                                                                                            |

Another **77 entries changed only the “assertion summary” column** (their gate and disposition did
not change): most gained `match_panicxN` in the summary because their bodies contain the `match` +
`panic!` form, and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The loosening changes only the “Passes Neither” category**: that category is the machine’s
**confident verdict** (no assertions anywhere in the body), and its criterion is a hard requirement.
“Retirement Candidate” is only a pool awaiting manual review, and the size of that pool is not a
verdict. All other buckets follow the original criteria. Result: gates—Passes Neither 14 → 11 ·
Pending Judgment 923 → 926; dispositions—Retirement Candidate 103 → 100 · Pending Judgment 411
→ 414.

### Existing 11 “Passes Neither” Entries: Per-Item Review Conclusions

After reading the original source for all 11 repository-wide “Passes Neither” entries, **all 11
genuinely contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and
no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, proving only that it does not crash                                  | Genuinely no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were kept by the 0.6-11a
decision table because it **could not identify replacement coverage**; this review reaches the same
conclusion.

### Reverse Spot Check: Was the Loosening Excessive?

Five entries were sampled with the fixed seed (20261107) from the 88 entries newly recognized as
having assertions, and their source was read to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertion in the Original Source                                                                                                       |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm, with `panic!("Expected AssocType")` otherwise                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` otherwise                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` compares the constraint type in the matching arm, with `panic!("不是 Dynamic 变体…")` otherwise                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` otherwise                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message, with `panic!("不是 Disproved…")` otherwise |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the loosening was not excessive**. Reverse controls were also added to
`--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment; neither may
be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), all the new `--selftest` cases **failed**, with exit code 1; the new
implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores the entire
state.

## Fourth Retirement Batch (Executed 2026-11-07)

**Fourth batch: of the 10 “Retirement Candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend’s test directories), 1 was retired and 9 were
kept** (a single directory cluster; all three files were read and judged together:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **Three Gates** in Part Seven of coding-rules; Keep criteria = “a
unit-level observation point can only be replaced by another unit test; corpus/integration tests
belong to the process-boundary layer.” **A deletion must identify a specific replacement coverage
test by name; if none can be identified or understood, the entry is kept.**

- **1 entry retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)— `test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and then `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack
  is non-empty and that `stack[0].function_name == "main"` (pinning the top position), whereas the
  listed entry asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient)—the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 entries kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source, each is
  the **only unit-level observation point** for a particular property (the distinct magic/version
  branches under load, the YXBC routing layer, both sides of Weak’s Some/None, stepping with no
  frames, popping the stack on step_out, and an empty stack after run-to-completion). No unit test
  capable of replacing them can be identified ⇒ they are kept under the hard requirement. The
  per-item basis is recorded in the commit message (the decision table is not included on this
  page).
- **Figures**: repository-wide `#[test]` count 3409 → 3408; 1 deletion = `git diff` counts
  `-#[test]` on 1 line and `+#[test]` on 0 lines; the dominating test
  `test_capture_stack_during_execution` passes on its own. Census: Retirement Candidate 99 → 98 ·
  Pending Judgment 925 → 924 · Clause 1713 · History 313 · Proof 447 · Passes Neither 11 · Pending
  Verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed 2026-11-07)

**Fifth batch: 1353 unit tests were retired in bulk using the mechanical rule “for the same symbol
and result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single test under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-item argument)**: for the same symbol under test and
  the same assertion-result category, keep only the entry with the strongest assertion and delete
  the rest.
  - Symbol under test = a repository-internal symbol called in the test body (including one layer of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by repository-internal path and are not merged across modules by bare name.
  - Result category = a concrete value / a particular error code (E code) / a particular variant
    match / only `ok` / only `err` / only `should_panic`.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or `match` + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when equally strong, keep the first entry in
    the file.
  - If a test asserts multiple categories (making the primary category indeterminable), **keep it**
    rather than guessing.
- **Three exceptions (not a single entry was removed under them)**: ① the name or comment names
  `issue #` / regression / defect / incident (History Gate); ② a symbol has only one test (deleting
  it would leave the symbol without a unit-level observation point); ③ a `#[should_panic]` test is
  the symbol’s only should_panic case. **Zero of the 313 History Gate entries and 11 “Passes
  Neither” entries were retired.**
- **Figures**: repository-wide `#[test]` count 3408 → 2055; 1353 deletions = `git diff` counts
  `-#[test]` on 1353 lines and `+#[test]` on 0 lines. Census (by gate, current values after the
  0.6-19 sample-audit rescission): Clause 808 · History 313 · Proof 424 · Pending Judgment 499 ·
  Passes Neither 11. Census (by disposition, current values): Keep 737 · Pending Verification 1054 ·
  Pending Judgment 203 · Retirement Candidate 61. This batch’s retirements by gate were: Clause 902
  · Pending Judgment 428 · Proof 23 (0.6-19 moved 9 entries previously classified as
  “audit-confirmed genuine support” to Pending Verification, so the current values by gate and
  disposition differ from those at the close of the fifth batch).
- **Cleanup accompanying the deletions**: helper functions used exclusively by deleted tests,
  imports that became invalid, and struct fields that became unused were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries that the census originally
  classified as “Keep” were still deleted by this batch’s rule—23 current-state anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain
  terms** such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6
  entries whose clause support had been confirmed by the audit. This batch followed the closed list
  of the three criteria-card exceptions and did not additionally protect these two categories; to
  restore them, fill them back in using the Keep/Delete comparison table on this page.
- **Failure and rescission of the sample audit**: the 40-item sample was drawn from the test pool
  with a fixed seed. After the fifth batch, 38 entries from the original sample no longer existed,
  and the audit’s `--check` therefore consistently reported “missing 38, extra 38.” The sample audit
  was rescinded and deleted in 0.6-19 (its script, data file, and the generator’s dependency on it
  were all removed); see “Rescission of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed 2026-11-26)

**Sixth batch: the mechanism rollback from the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while 4 prohibition criteria had never landed in the repository.** This
batch does not use the Three Gates to decide whether tests “should be kept.” Instead, the mechanism
under test was **rolled back as a whole**: the criteria written for the downstream ambiguity
mechanisms of the first six rounds before 4.9.9 (candidate-provider priority / candidate-signature
comparison / owner compatibility inference / IR-side named-argument fallback / imported-name
resolution-point E5006 prohibition) were retired along with the mechanism. Without the mechanism,
there is no object under test. These deletions are recorded as a “batch” under coding-rules 7.3 and
do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27 downstream
    mechanism criteria from the first six rounds + 1 alias-import named-argument criterion). The 2
    retained entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired as a
    file. The file existed only in the intermediate 4.9.9 commit and appeared in neither its parent
    commit nor that version’s baseline table; after the prohibition was withdrawn there was no
    object under test, so this batch does not subtract any rows from the baseline table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture’s
    behavior no longer holds); the same-named corpus differential baseline entry was deleted in the
    same batch. The baseline accounting is stated separately: **relative to direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state included the fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained entries satisfy the **History Gate** (they pin a real
  defect recorded in 4.9.9: a cross-unit named argument could not obtain the declared parameter
  name, so `E1014 available` was empty). Most of the 28 retired entries—the downstream mechanism
  criteria added in the first six rounds—originally matched the History Gate, but their reason for
  deletion **was not** the Three Gates (they were not judged worthless); the mechanism under test
  was rolled back.
- **Replacement coverage**: cross-unit named arguments for bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries)
  remain unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable in the public syntax and is a defensive
  guard whose unit test prevents accidental deletion).
- **Figures** (after this batch’s regeneration): repository-wide `#[test]` count 2680 / 334 files;
  the previous baseline table had 2688 entries → the current tree has 2680 (−8); 1 entry exists in
  the current tree but not the old table, 9 entries exist in the old table but not the current tree,
  and 0 same-key rows had their contents recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Rescission of the Sample Audit (0.6-19)

**Rationale**: the sample audit (0.6-10) measured the “actual support rate of clause citations,” but
after 0.6-18 the Keep rules no longer examine citations at all (they changed to “for the same symbol
and result category, keep only the strongest entry,” and the test pool shrank from 3408 to 2055). Of
the original 40 sample entries, 38 no longer existed, and the audit’s `--check` consistently
reported “missing 38, extra 38”—keeping it would only cause continuous alarms. Therefore, it was
**rescinded and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-item sample with a fixed seed) and its JSON data file (the per-item decisions and basis for all
40 entries).

**Generator dependency removed**: the generator previously read that JSON and classified “audit
confirms genuine support” as “Clause Gate + Keep.” That branch was removed—**there is no longer an
“audit-confirmed” tier for clause citations**; they all fall under “Clause / Pending Verification.”

**Distribution changes** (all 2055 repository-wide `#[test]` entries are **unchanged**, and the TSV
was regenerated): Keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuinely
supported fell back to Pending Verification); Pending Verification 1045 → 1054; by gate: Clause 811
→ 808, Pending Judgment 496 → 499 (all others unchanged: History 313 · Proof 424 · Passes Neither
11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs only lexical decisions and accurately states its boundaries:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “no assertions”—the bodies of all entries in the first batch (26: 21 retired / 5
  kept) and second batch (18: 11 retired / 7 kept) were manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator finds a function body, it
  balances braces; braces in string/character literals and comments skew the balance and truncate
  the body. `test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated to
  the end of the file, causing the “assertion summary” to pick up the rest of the file and placing
  it in “Pending Judgment” rather than “Retirement Candidate.” It now masks non-code regions
  (strings / character literals / line comments / block comments / raw strings) before balancing the
  braces; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such calls were
  misclassified as having “no assertions anywhere in the body.” At the time, 4 of the
  repository-wide 15 “Passes Neither” entries actually had assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been broadened to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criteria Correction”
  below.
- **The Proof Gate is not judged**: any test that “fails both gates” is classified only as “Pending
  Judgment” or “Retirement Candidate”; the generator never declares that it “should be deleted.”
- **No cross-file deduplication**: exactly duplicated tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations always remain pending verification**: a verifiable section number in the file
  header only shows that the test “maps to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so even a Clause Gate
  match advances only to “Pending Verification” and must be confirmed by a human before the test can
  be kept.

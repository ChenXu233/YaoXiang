---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Pre-work for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the repository
according to [Part Seven of coding-rules](./coding-rules.md) and its **three gates (Clause / History
/ Proof)**, producing a rerunnable per-item decision table. A 40-item stratified audit of the Clause
Gate measured the proportion of tests that “cited a clause but could not support their assertions”
and thereby **tightened the criteria**. That audit was repealed and deleted in 0.6-19. **This page
and the generator itself only read tests and do not modify them**; test retirement is carried out in
batches (one commit per batch, fully revertible with `git revert`), and the results are recorded in
the batch-retirement subsections below and in the commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-item decision table (2,811 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Methodology

### Scan Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **2,811** (351 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Meaning of a match                                                    |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Clause Gate (tightened in 0.6-10) | The first 25 lines of the file contain a **verifiable reference**: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are assessed together with their parent `mod.rs`                                                                                                                                                                                                                          | The test maps to a specific, nameable clause                          |
| History Gate                      | The test function body, function doc comment, or **file header** (for example, `//! Regression context: issue #226`) identifies a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                         | The test pins down an incident that has actually occurred             |
| Proof Gate                        | **Cannot be determined by machine** (“Would it fail if replaced with a different, correct implementation?” requires human judgment). Therefore, every test that fails the first two gates is placed under “Pending Adjudication” and is never automatically classified as “Fail All Gates”; the sole exception is a body with **no assertions whatsoever** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | The machine can only return “Pending Adjudication” or “No Assertions” |

Rationale for tightening: The Clause Gate in 0.6-9 only required the file header to **contain the
token `§`/`RFC`/`SPEC`**, so 2,403 tests were classified as “Keep”. A 40-item stratified sample in
0.6-10 found that **half of the citations did not support the assertions** (mis-citation rate: 50%;
95% interval: 35%–65%)—this measurement was the **direct reason for abandoning the rule of keeping a
test merely on the basis of a citation**. After tightening, only section-number forms count, and
**having a citation still does not mean that the citation supports the assertion**—all clause
references stop at “Pending Verification”. (The sample audit was repealed and deleted in 0.6-19: as
the test pool shrank through retirement, 38 of the original 40 samples no longer existed, and
`--check` consistently reported “38 missing, 38 extra.” The conclusion is retained, but the audit
artifacts are no longer maintained.)

Rationale for the file-header radius: This repository’s convention is to put “Regression context:
issue #N” in the file header rather than repeat it in each test comment. Looking only at a test’s
own comments would miss the medical history of an entire file (measured: 7 tests under the test-only
radius, versus 291 under the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “Keep”** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and project-shape tests under `tests/project-corpus/**`
  (behavioral criterion surfaces);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and operating across a process boundary);
- Status quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                             |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the History Gate matches, or the Proof Gate applies (spec-shaped criterion surface / status quo anchor name)                                                        |
| Pending Verification | A clause is cited (with a section number, or only a whole RFC without a section number), but the citation has not been manually confirmed—it must be verified before it can be kept |
| Retirement Candidate | The test fails both gates and its assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the Proof Gate still requires manual review      |
| Pending Adjudication | The test fails both gates but contains strong assertions, so the machine reaches no conclusion                                                                                      |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, batch 7e, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

| Gate                                                                      | Count     |
| ------------------------------------------------------------------------- | --------- |
| Clause (has a verifiable reference)                                       | 1,055     |
| History                                                                   | 603       |
| Proof (spec-shaped criterion surface / status quo anchor)                 | 581       |
| Pending Adjudication (fails both gates; Proof Gate requires human review) | 566       |
| Fail All Gates (no assertions in the body)                                | 6         |
| **Total**                                                                 | **2,811** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,184** | 737 (+441)                        |
| Pending Verification | 1,336     | 1,054 (+282)                      |
| Pending Adjudication | 232       | 203 (+29)                         |
| Retirement Candidate | 59        | 61 (−2)                           |
| **Total**            | **2,811** | 2,055 (+750)                      |

Structure of “Keep”: 1,184 = Proof Gate 581 (spec-shaped criterion surface 525 + status quo
anchors 56) + History Gate 603. File-level criterion: of 351 test files, the **Clause Gate covers
128**.

Regeneration reconciliation (L3-2 display criteria + repair round 2): Relative to the ingested table
before L3-2 (2,805), 6 tests were added (5 display-criteria cases + 1 E1011/E1099 end-to-end
qualified-name assertion), 0 were deleted, and 1 row’s content was recomputed
(`test_multifile_cross_unit_same_named_type_alias_imports_stay_distinct`, assertion summary
assertx1→assertx2), yielding 2,811 rows. Each key-by-key record is stored in the TSV.

Latest full regeneration (after L3-2 display criteria + repair round 2): 2,811 rows, matching the
current tree key by key (`--check` exits with code 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Structure of “Keep”**: 737 = Proof Gate 424 (spec-shaped criterion surface 390 + status quo
   anchors 34) + History Gate 313. Of the original 2,897 tests, the 2,121 that had been “kept on the
   strength of a single citation” are now classified as Pending Verification. After the sample audit
   was repealed in 0.6-19, the 9 tests previously classified as “Keep because the audit confirmed
   genuine support” also moved to Pending Verification—clause references no longer have an
   “audit-confirmed” tier.
2. **History Gate 47 → 313**: These are not new pieces of history, but **label realignments**. In
   0.6-9, tests that matched both the Clause and History Gates were recorded under the Clause Gate.
   After tightening, a Clause Gate match no longer automatically resulted in “Keep,” so these tests
   had to be caught by the History Gate, and their counts were included there. The total number kept
   was therefore unaffected (the tests in this batch were also classified as “Keep” in 0.6-9).

File-level criteria at the time: of 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. The reasons for each difference
are listed below:

| Item                           | 0.6-2 Survey                   | Current                                                                                                 | Reason for the difference                                                                                                                                                                                                                                                                     |
| ------------------------------ | ------------------------------ | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3,443                          | 2,055                                                                                                   | After 0.6-2, 2 tests were added (check-criteria regression tests for E3005 and E3022), 21 no-assertion tests were removed under the first batch, 11 weak-assertion tests under the second batch, 2 under the third batch, 1 under the fourth batch, and 1,353 under the fifth batch; net −388 |
| Number of test files           | 296                            | 285                                                                                                     | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                       |
| Clause Gate                    | 227 files (77%)                | 136 files after tightening; 808 by item                                                                 | The criterion was tightened from “the token appears” to “there is a section number `§<number>`,” nearly halving the file count; the fifth batch retired 902 tests, and after the sample audit was repealed in 0.6-19, another 9 tests moved from “Keep” to Pending Verification               |
| History signal                 | 442 tests / 148 files          | 313 in the gate; three radii: test itself 7 / file header 291 (38 files) / entire file 1,218 (79 files) | The 148 files in the 0.6-2 survey are broader than the current entire-file radius of 79 files, and its vocabulary/scope was larger; the current calculation strictly follows the four signals in the criterion card                                                                           |
| Characterization strong signal | 1,176 (34%) / strong 631 (18%) | Not tested                                                                                              | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gate’s authority                                                                                                                                                                       |
| Weak assertions                | 473 (14%)                      | See the “Assertion Summary” column in the TSV                                                           | The counting units differ: 0.6-2 counted patterns that “only assert is_ok/is_some”; the current calculation uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                    |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The Clause Gate had previously been significantly overstated**: Under the old criterion, 2,403
   tests were classified under the Clause Gate / as “Keep.” The sample audit measured a 50%
   mis-citation rate (95% interval 35%–65%)—“having a citation” and “the citation supporting the
   assertion” are different things, and the old criterion treated the former as the latter. (The
   sample audit was repealed and deleted in 0.6-19; its conclusion is retained. See “Sample Audit
   Repeal” below for the reason for deletion.)
2. **After tightening, approximately 1,202 tests genuinely have clause support** (range: 846–1,557).
   The rest must either obtain Pending Verification or be judged under the History Gate / Proof
   Gate.
3. **The retirement surface is unrelated to clause mis-citations**: The 136 candidates had no
   clauses (no assertions / weak assertions). The first batch retired 21 tests, the second retired
   11, the generator correction added 1, the third batch removed 2, the 0.6-15 criteria correction
   removed 3, the redundant scan removed 1, the fourth batch removed 1, and the fifth batch removed
   1,353 under the mechanical rule “for the same symbol and result category, keep only the strongest
   test,” reducing the candidates to 61. The fifth batch’s retirements by gate were: Clause 902 ·
   Pending Adjudication 428 · Proof 23 · History 0 · Fail All Gates 0—**not a single History Gate
   test or zero-assertion test was removed**.
4. **The History Gate is the largest legitimate source of “Keep”** (313 tests): it demonstrates that
   “pinning down a real incident” is more reliable than “copying a sentence from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**Batch 1: Of the 26 “no assertions” tests in `src/frontend/core/types/eval/tests/`, 21 were retired
and 5 were kept** (a single directory cluster; criterion = all **three gates in Part Seven of
coding-rules** fail: no Clause Gate match, no History Gate match, and no assertions anywhere in the
body). The per-item decisions and “same-cell coverage” are provided by the 0.6-11a decision table
(21 deleted / 5 kept). This page does not repeat the reasons; it records only the execution result.

- **21 retired** (2 in `normalizer.rs` + 19 in `reducer.rs`): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 kept** (the decision table could not identify replacement coverage, so they were kept under
  the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back in full.

## Second Retirement Batch (Executed, 2026-11-06)

**Batch 2: Of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 were kept** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates in Part Seven of coding-rules** fail: no Clause Gate match and no
History Gate match, and the body contains only weak assertions such as `is_some()` / `is_none()`—it
does not pin down binding power or the parse result).

The difference between this batch and the first must be stated clearly: these tests **do contain
assertions** and are not empty tests. The reason for retirement is “all three gates fail + zero
criterion increment,” not “there are no assertions.” Every test selected for deletion identifies a
**unit-level replacement test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, as well as `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the per-item reasons (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the Proof Gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole
  **unit-level** observation points for their corresponding facts, and the repository contains no
  second unit test that observes them); **the History Gate applies** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back in full.

## Generator Correction (0.6-13)

**`body_span` truncates a function body when it encounters braces inside literals — fixed.**

The old implementation found function bodies by balancing braces without distinguishing real code
from braces inside string / character literals or comments. Forms such as `tokenize("{")` are common
in Rust source, so the balance became skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was formerly truncated to the end of the file, causing the “Assertion
Summary” to capture the remainder of the file (`matchesx11 assertx24 …`) and the test to be
classified as “Pending Adjudication” rather than “Retirement Candidate”—**an incorrect
classification**.

Fix: Add `mask_noncode`, which first replaces the contents of string literals / character literals /
line comments / block comments (including nested ones) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, so line numbers and line counts do not change), and
only then balances the braces. **The mask is used solely to locate function-body boundaries**;
assertion statistics and the History Gate still read the original source, and the criteria
themselves have not been relaxed. `--selftest` now includes 4 cases (paired and unpaired braces in
ordinary strings, braces in raw strings and block comments, and braces in character literals), each
followed by a sentinel test—the old implementation found the wrong boundary in all 4 cases, while
the new implementation finds all of them correctly.

### Tests Affected by the Same Bug: 11

Counting method: Compare the **function-body boundaries before and after the fix** test by test and
file by file (old implementation: balance against literals; new implementation: balance after
masking). A test is affected if its boundaries differ. Of 3,413 tests in the repository, the old
implementation found the wrong boundary for **11**:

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

### Classification Differences Before and After the Fix: 2

For the other 9 tests, **8 affect only the “Assertion Summary” column** (their classification is
unchanged), and **1 has no change even in the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, and that line contained no assertion tokens). The 8 summary changes are recorded individually
in the commit message.

| Test Name                   | File                                          | Old Classification                          | New Classification                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending Adjudication / Pending Adjudication | Pending Adjudication / **Retirement Candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the function body contains a § section number or an issue/regression/defect/incident ⇒ both the Clause and History Gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement Candidate (a candidate is not a verdict; the Proof Gate still requires manual review)                                                         |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending Verification**               | The old implementation truncated the function body to the end of the file, causing the swallowed text to contain “regression/defect/incident” and falsely satisfy the History Gate; the real function body contains no such terms ⇒ the History Gate no longer applies; the file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the Clause Gate matches, but the references were not confirmed by the sample audit ⇒ Pending Verification |

The distribution changes accordingly: Clause 1,713 → 1,714 · History 314 → 313 · Keep 776 → 775 ·
Pending Verification 2,121 → 2,122 · Pending Adjudication 412 → 411 · Retirement Candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3,413)**—this round changed only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed, 2026-11-07)

**Batch 3: The 5 Retirement Candidates under `src/middle/passes/codegen/tests/` were adjudicated
individually; 2 were retired and 3 were kept.** (a single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates in Part Seven of
coding-rules** fail.)

This batch uses the **Keep criterion** established by the previous batch: a unit-level observation
point may only be replaced by another **unit test**; corpus / integration tests operate at the
process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **literally
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after removing
    comments, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the “`execute_module` entry
    path returns non-Void,” but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strictly
    stronger coverage: positive lookup (`lookup("a").is_some()`), negative lookup
    (`lookup("b").is_none()`), the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical in shape to the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “a name cannot be found after it is
    popped” follow the same path in `SymbolScopeManager::lookup` (walk each layer’s
    `scope.get(name)`, returning `None` when not found) ⇒ this test adds zero increment. Replacement
    coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that “does
    not go through serialization for direct execution” (the serialized variant is a different path),
    and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    separate overflow check and does not cover this function; no second test in the repository makes
    `to_reg` go out of range). `is_err()` is a discriminating assertion (removing the guard would
    make the test fail), not merely proof that the code did not panic.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back in full.

### One Census Blind Spot Discovered in This Batch (**Fixed in 0.6-15**; see “Generator Criteria Correction” below)

The census’s recognition of “delegated assertions” uses `\b(assert|check)[A-Za-z_]*\s*\(` and
**cannot match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call
such as `assert_slot_is_42(&interp)` is **not recognized as an assertion**— causing 2 of the 5
candidates in this batch to be incorrectly classified as “no assertions anywhere in the body.”

After all 15 repository-wide “Fail All Gates” entries were reviewed individually (expanding helper
names to allow digits and additionally recognizing the `match` + `panic!` form): **4 actually
contained assertions**—3 used the numeric helper above (`assert_slot_is_42`), and 1 was
`test_weak_from_arc` in `src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it does in fact assert). The
remaining 11 genuinely contain no assertions at all.

**Directly removing these 4 under the machine’s “Fail All Gates” classification would have deleted
tests with valid criteria**—they were retained only after individual human review in this batch; the
generator-side fix is described under “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains
3,411); it changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **The name portion of delegated assertions now allows digits**: `\b(assert|check)[A-Za-z_]*\s*\(`
   → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could not match helper names such as
   `assert_slot_is_42(&interp)`, so any test containing such a call was treated as “having no
   assertions anywhere in the body.”
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in an arm, so `assert!` is not visible lexically (test-specification rule
   6.1 requires `assert!(matches!(...))`, but existing code contains this form). Recognition method:
   after the `match` keyword, scan the expression up to the first `{`; determine the opened block’s
   boundary through **brace balancing**, and count it as an assertion only if `panic!(` occurs
   inside the block. **The decision is made on masked lines**— braces inside strings and comments do
   not participate in balancing, and `panic!` inside a comment is not treated as an assertion.

### Classification Differences: 3 (the gate and disposition changed)

| Test Name                                           | File                                           | Old Classification                    | New Classification                          | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fail All Gates / Retirement Candidate | Pending Adjudication / Pending Adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, while the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fail All Gates / Retirement Candidate | Pending Adjudication / Pending Adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                     |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fail All Gates / Retirement Candidate | Pending Adjudication / Pending Adjudication | Same as above (the serialization round-trip test)                                                                                                                                                                                                            |

Another **77 entries changed only the “Assertion Summary” column** (the gate and disposition did not
change): most summaries gained `match_panicxN` (the body contains a `match` + `panic!` form), and 4
gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries; `src/package/tests/cache.rs`: 1
entry—helper names containing digits).

**The relaxation changes only the “Fail All Gates” tier**: this tier is the machine’s
**high-confidence verdict** (no assertions anywhere in the body), and its criterion is a hard
requirement; “Retirement Candidate” is merely a pool awaiting manual review, so the size of that
pool is not a verdict. All other classifications, including the weak-assertion pool, continue to use
the original criteria. Result: Gate Fail All Gates 14 → 11 · Pending Adjudication 923 → 926;
Disposition Retirement Candidate 103 → 100 · Pending Adjudication 411 → 414.

### Existing “Fail All Gates” Entries: 11, with Individual Review Conclusions

After reading the original source for all 11 repository-wide “Fail All Gates” entries, **all 11
genuinely contain no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, merely ensuring that it does not crash                               | Genuinely no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Of these, 5 (`test_normalizer_context` and the 4 in reducer.rs) were classified as “Keep” in the
0.6-11a decision table because **no replacement coverage could be identified**; the present review
reached the same conclusion.

### Reverse Spot Check: Did the Relaxation Go Too Far?

From the 88 entries “newly recognized as assertions,” 5 were selected using the fixed seed
(20261107) and their source was read to confirm that they really assert:

| Spot-Check Entry                                            | File                                                 | Assertion in the Source                                                                                                                             |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` assertions in the matching arm; `panic!("Expected AssocType")` if it does not match                                                |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                         |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` compares the constraint type in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                                  |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                               |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` assertions in the matching arm validate the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert a concrete value or concrete variant (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither
may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

Rolling the generator back to the old implementation (`HELPER_RE` without digits + recognition of
the `match` + `panic!` form disabled) makes all the new `--selftest` cases **fail**, with exit code
1; the new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores them in full.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Batch 4: Of the 10 “Retirement Candidates” in the directory cluster `src/backends/interpreter/`
(the interpreter backend’s test directory), 1 was retired and 9 were kept** (a single directory
cluster; all three files were read together before deciding: `tests/bytecode_load.rs`: 4 tests ·
`tests/weak.rs`: 2 tests · `executor/tests/debug.rs`: 4 tests). Criterion = the **three gates in
Part Seven of coding-rules**; Keep criterion = “a unit-level observation point may only be replaced
by another unit test; corpus/integration tests operate at the process-boundary layer”; **a deletion
must identify a specific replacement-coverage test name; if it cannot be identified or understood,
the test is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step, then
  obtain `capture_stack`), and its assertion is **strictly stronger**: it asserts that the stack is
  non-empty and that `stack[0].function_name == "main"` (pinning down the top position), whereas the
  listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source, each is
  the **sole unit-level observation point** for some property (the load magic/version branches
  differ, the YXBC routing layer, both sides of Weak Some/None, stepping with no frames, `step_out`
  popping the stack, and running to completion with an empty stack). No unit test capable of
  replacing them could be identified ⇒ they were kept under the hard requirement. See the commit
  message for the per-item basis (the decision table is not included in this page).
- **Figures**: Repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominating test `test_capture_stack_during_execution` passes when
  run separately. Census: Retirement Candidate 99 → 98 · Pending Adjudication 925 → 924 · Clause
  1,713 · History 313 · Proof 447 · Fail All Gates 11 · Pending Verification 2,121 · Keep 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back in full.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Batch 5: Under the mechanical rule “for the same symbol and result category, keep only the
strongest test,” 1,353 unit tests were retired in bulk** (only unit tests under `src/**/tests/**`
were changed; not a single test under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without individual justification)**: For the same symbol under
  test + the same assertion-result category, keep only the test with the strongest assertion and
  delete the others.
  - Symbol under test = a repository-local symbol called in the test body (including one layer
    passed through a helper in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository-local call). Symbols are qualified by repository path
    and are not merged across modules based on bare names.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    ok only / err only / should_panic only.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when tests in the same group are equally
    strong, keep the one that appears first in the file.
  - **Keep** a test when it asserts multiple categories (making the primary category indeterminate);
    do not guess.
- **Three exceptions (not one test was removed under them)**: ① The name or comment names `issue #`
  / regression / defect / incident (History Gate); ② A symbol has only one test (removing it would
  leave the symbol without a unit-level observation point); ③ A `#[should_panic]` test is the
  symbol’s only should_panic test. **Zero of the 313 History Gate tests and 11 “Fail All Gates”
  tests were retired.**
- **Figures**: Repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts
  `-#[test]` 1,353 lines and `+#[test]` 0 lines. Census (by gate, current values after the sample
  audit was repealed in 0.6-19): Clause 808 · History 313 · Proof 424 · Pending Adjudication 499 ·
  Fail All Gates 11. Census (by disposition, current values): Keep 737 · Pending Verification 1,054
  · Pending Adjudication 203 · Retirement Candidate 61. This batch’s retirements by gate were:
  Clause 902 · Pending Adjudication 428 · Proof 23 (in 0.6-19, 9 entries previously classified as
  “the audit confirmed genuine support” were reclassified as Pending Verification, so the current
  values by gate and disposition differ from those at the time the fifth batch was closed).
- **Cleanup accompanying the deletions**: Helper functions used only by deleted tests, imports that
  became unused, and struct fields that became unused were removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions requiring a record**: There were 29 tests that the census originally
  classified as “Keep” but that this batch’s rule still deleted—23 status quo anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain
  terms** such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6
  clause references confirmed by the audit to have genuine support. This batch followed the closed
  list of three exceptions in the criterion card and did not add protection for these two
  categories; to restore them, populate the corresponding entries from this page’s keep/delete
  comparison table.
- **Failure and repeal of the sample audit**: The 40-item sample was drawn from the test pool using
  a fixed seed. After the fifth batch, 38 of the original samples no longer existed, so the audit’s
  `--check` consistently reported “38 missing, 38 extra.” The sample audit was repealed and deleted
  in 0.6-19 (the script, data file, and generator dependencies were removed together); see “Sample
  Audit Repeal” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back in full.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Batch 6: Mechanism rollback from the 4.9.9 narrowing round—28 tests were retired along with the
mechanism, and 4 prohibition criteria had never been committed.** This batch does not decide whether
the tests should be kept under the three gates. Instead, the mechanism under test was **rolled back
as a whole**: criteria written during the first six rounds of 4.9.9 for downstream ambiguity
mechanisms (candidate-provider priority / candidate-signature comparison / owner-compatibility
inference / IR-side named-argument fallback / import-name resolution-point E5006 prohibition) were
retired along with the mechanism—there was no longer any subject for the tests to observe. Such
deletions are recorded under the “batches” provision of coding-rules 7.3 and do not enter the
retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 tests (28 deleted: 27
    downstream-mechanism criteria from the first six rounds
    - 1 criterion for named arguments through an alias import). The 2 retained tests pin down the
      minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: All 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent
    commit nor that release’s ingested table included it; after the prohibition was withdrawn, there
    was no subject to test, so this batch does not decrement the ingested table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture’s behavior
    no longer holds); the same-named corpus differential-baseline entry was deleted in the same
    batch. The baseline is recorded separately: **relative to the direct parent commit `ac810e97`,
    405 → 404 lines** (the intermediate state had contained this fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: The 2 retained tests satisfy the **History Gate** (they pin down a real
  defect registered in 4.9.9: cross-unit named arguments could not obtain the declaration-time
  parameter name, leaving `E1014 available` empty). Although most of the 28 retired tests’
  downstream-mechanism criteria originally satisfied the History Gate, the reason for their deletion
  **is not** one of the three gates (it is not a judgment that they were unworthy); the mechanism
  was rolled back.
- **Replacement coverage**: Cross-unit named arguments through bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver tests + 5 integration tests) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this shape is unreachable in the public syntax and is a
  defensive guard, and the unit test merely prevents accidental deletion).
- **Figures** (after this batch’s regeneration): Repository-wide `#[test]` 2,680 across 334 files;
  the previous ingested table had 2,688 entries → the current tree has 2,680 (−8); 1 entry exists in
  the current tree but not in the old table, 9 entries exist in the old table but not in the current
  tree, and 0 same-key rows had their content recomputed.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back in full.

## Sample Audit Repeal (0.6-19)

**Criterion**: The sample audit (0.6-10) measured the “true support rate” of clause references, but
the retention rules after 0.6-18 no longer examine references (they changed to “for the same symbol
and result category, keep only the strongest test,” reducing the test pool from 3,408 to 2,055). Of
the original 40 samples, 38 no longer existed, and the audit’s `--check` consistently reported “38
missing, 38 extra”—keeping it would only produce a continuous stream of alarms. Therefore, it was
**repealed and deleted**.

**What was deleted**: The sample-audit script under `scripts/dev/` (the one that reproduced the 40
samples using a fixed seed) and its JSON data file (the 40 per-item decisions and rationales).

**The generator’s dependency was removed at the same time**: The generator previously read this JSON
and classified “audit-confirmed genuine support” as “Clause Gate + Keep.” That branch has been
deleted—**clause references no longer have an “audit-confirmed” tier** and always fall under “Clause
/ Pending Verification.”

**Distribution changes** (all 2,055 repository-wide `#[test]` functions remained unchanged; the TSV
was regenerated): Keep 746 → 737 (−9: the 9 previously confirmed by the audit to have genuine
support moved back to Pending Verification); Pending Verification 1,045 → 1,054; by gate: Clause 811
→ 808, Pending Adjudication 496 → 499 (the others unchanged: History 313 · Proof 424 · Fail All
Gates 11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back in full.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical classification only, and states its boundaries honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as having “no assertions”—the first batch’s 26 tests (21 retired / 5 kept) and the
  second batch’s 18 tests (11 retired / 7 kept) were all manually reviewed function by function.
- **Function-body boundaries (fixed in 0.6-13)**: When the generator finds a function body, it
  balances braces; braces in string / character literals or comments can skew the balance and
  truncate the body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was formerly
  truncated to the end of the file, causing the “Assertion Summary” to capture the remainder of the
  file and the test to be classified as “Pending Adjudication” rather than “Retirement Candidate.”
  It now masks non-code regions (strings / character literals / line comments / block comments / raw
  strings) before balancing; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as having “no assertions anywhere in the body.” At the time, 4 of the
  repository’s 15 “Fail All Gates” entries actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criteria Correction”
  below.
- **The Proof Gate is not adjudicated**: Every test that “fails both gates” falls under either
  “Pending Adjudication” or “Retirement Candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: Completely duplicate tests are not identified in this table
  (0.6-2 measured them at only 1%, which does not constitute a retirement surface).
- **Clause references always require verification**: A verifiable section number in the file header
  only means that “the test maps to a specific, nameable clause”; it does not mean that the
  reference supports the assertion. The machine does not judge whether it does, so even a Clause
  Gate match stops at “Pending Verification” and must be verified by a human before the test can be
  kept.

---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable, per-test decision table.
A sample audit of the clause gate (40 entries) measured the proportion of tests that “cited a clause
but could not support the assertion” and consequently **tightened the criteria**. That audit was
repealed and deleted in 0.6-19. **This page and the generator itself only read tests and do not
modify them**; test retirement is performed in batches (one commit per batch, each revertible as a
whole with `git revert`), and the results are recorded in the per-batch retirement subsections below
and in the commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                 |
| ----------------------------------- | --------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2802 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                             |

## Definitions

### Scanning Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2138                 |
| `tests/integration`                                                      | 463                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2802** (351 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Meaning of a Hit                                               |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable entry** appears in the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                                  | The test maps to a specific, identifiable clause               |
| History gate                      | The test function body, function doc comment, or **file header** (such as `//! Regression background: issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                | The test pins down an incident that actually occurred          |
| Proof gate                        | **The machine cannot determine this** (“If it were replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, anything that fails the first two gates is classified as “pending adjudication,” never automatically as “fails all.” The sole exception is a test with **no assertions at all** in its body (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned |

Rationale for tightening: The 0.6-9 clause gate only required the file header to **contain the text
`§`/`RFC`/`SPEC`**, resulting in 2403 entries being classified as “keep.” The 40-entry stratified
sample measured in 0.6-10 found that **half of the citations could not support their assertions**
(mis-citation rate: 50%, 95% interval: 35%–65%). This measurement was the **direct reason for
abandoning the practice of keeping a test based on a single citation**. After tightening, only the
section-number form is recognized, and **having a citation still does not mean the citation supports
the assertion**—all clause citations stop at “pending review.” (This sample audit was repealed and
deleted in 0.6-19: as the test pool shrank through retirement, 38 entries in the original sample no
longer existed, and `--check` always reported “missing 38 entries, extra 38 entries.” The conclusion
is retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: This repository’s convention is to place text such as
“Regression background: issue #N” in the file header rather than repeating it in each test comment.
Looking only at each test’s own comments would miss the history of the entire file (measured: the
test’s own radius yielded 7 entries, while the file-header radius yielded 291 entries).

### Categories That Are Never Retired

The following tests are **always classified as “keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and project-shape tests under `tests/project-corpus/**`
  (behavior-criteria surfaces);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and therefore across process boundaries);
- Status quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the history gate is hit, or the proof gate applies (spec-shaped directories / status-anchor names)                                                                       |
| Pending review       | A clause was cited (either with a section number or only as a reference to an entire RFC), but the citation has not been manually confirmed—a human must verify it before it can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or none). A candidate is not a verdict; the proof gate still requires manual review                             |
| Pending adjudication | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                    |

## Distribution (Regenerated on 2026-11-30; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init-test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria and L3-1 identity switch)

| Gate                                                                | Count    |
| ------------------------------------------------------------------- | -------- |
| Clause (with a verifiable entry)                                    | 1054     |
| History                                                             | 602      |
| Proof (spec-shaped criteria surface / status anchors)               | 574      |
| Pending adjudication (both gates fail; proof awaits human judgment) | 566      |
| Fails all (no assertions in the test body)                          | 6        |
| **Total**                                                           | **2802** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1176** | 737 (+439)                        |
| Pending review       | 1335     | 1054 (+281)                       |
| Pending adjudication | 232      | 203 (+29)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2802** | 2055 (+747)                       |

Structure of “keep”: 1176 = 574 from the proof gate (518 spec-shaped criteria surfaces + 56 status
anchors) + 602 from the history gate. File-level figures: among 351 test files, the **clause gate
covers 128**.

Regeneration reconciliation: this regeneration agrees key by key with the checked-in table (0 added,
0 removed, 0 content recomputations), with 2802 rows. The key-by-key records are in the TSV.

Latest full regeneration (after closing out 4.9.12 table-key normalization): 2802 rows, key by key
consistent with the current tree (`--check` exits with 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Structure of “keep”**: 737 = 424 from the proof gate (390 spec-shaped criteria surfaces + 34
   status anchors) + 313 from the history gate. Of the original 2897 entries, the 2121 that had been
   “kept based on a single citation” are now pending review. (After the sample audit was repealed in
   0.6-19, another 9 entries that had been classified as “audit-confirmed genuine support” were also
   moved to pending review—clause citations no longer have an “audit-confirmed” tier.)
2. **History gate 47 → 313**: This was not an increase in history entries, but a **relabeling**—in
   0.6-9, entries that hit both the clause and history gates were recorded under the clause gate.
   After tightening, a clause no longer automatically resulted in “keep,” so the history gate had to
   catch these entries. The total number kept was therefore unaffected (those tests were also kept
   in 0.6-9).

File-level figures at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey numbers are the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 Survey                  | This Census                                                                                                       | Reason for the Difference                                                                                                                                                                                                                                                                               |
| ------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                              | 2 entries were added after 0.6-2 (check-criteria regression tests for E3005 and E3022); 21 no-assertion tests were removed under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third batch, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                               | 11 whole files were retired in the fifth batch                                                                                                                                                                                                                                                          |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 entries                                                                           | The criterion was tightened from “the text appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and the repeal of the sample audit in 0.6-19 moved another 9 entries from “keep” to pending review                                |
| History signals                 | 442 entries / 148 files       | 313 entries within the gate; three radii: test itself 7 / file header 291 (38 files) / whole file 1218 (79 files) | The 148 files in the 0.6-2 survey covered even more than the 79 files in this census’s whole-file radius because its vocabulary and scope were broader; this census strictly follows the four gate-level signals                                                                                        |
| Strong characterization signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                      | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gate’s authority                                                                                                                                                                                 |
| Weak assertions                 | 473 (14%)                     | See the “assertion summary” column in the TSV                                                                     | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; this census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                      |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The previous clause-gate results were significantly inflated**: under the old criterion, 2403
   entries were classified as “clause/keep.” The sample audit measured a mis-citation rate of 50%
   (95% interval: 35%–65%)—“having a citation” and “having a citation that supports the assertion”
   are different things, and the old criterion treated the former as the latter. (The sample audit
   was repealed and deleted in 0.6-19; its conclusion is retained, and the reason for deletion
   appears in “Repeal of the Sample Audit” below.)
2. **After tightening, approximately 1202 entries genuinely have clause support** (range: 846–1557).
   The remainder must either receive pending-review confirmation or should be judged through the
   history/proof gates from the outset.
3. **The retirement surface is unrelated to mis-cited clauses**: the 136 candidates were unrelated
   to clauses (they had no assertions or only weak assertions). The first batch had already retired
   21 entries, the second batch 11, the generator correction added 1, the third batch removed 2, the
   0.6-15 criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1,
   and the fifth batch removed 1353 (using the mechanical rule “for the same symbol and result
   category, keep only the strongest entry”). Candidates fell to 61. Distribution of the fifth
   batch’s retirements by gate: clause 902 · pending adjudication 428 · proof 23 · history 0 · fails
   all 0—**not one history-gate or zero-assertion entry was removed**.
4. **The history gate is the largest legitimate source of “keep” entries** (313 entries): it
   demonstrates that “pinning down an actual incident” is more reliable than “copying a sentence
   from an RFC.”

## First Retirement Batch (Executed on 2026-11-06)

**First batch: retire 21 of the 26 “no-assertion” tests under `src/frontend/core/types/eval/tests/`
and keep 5** (a single directory cluster; criterion = all **three gates fail** under Part Seven of
coding-rules: no clause gate, no history gate, and no assertions in the test body). The per-test
decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21 removed / 5 kept).
This page does not repeat the reasons and only records the execution result.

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
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls back the whole batch.

## Second Retirement Batch (Executed on 2026-11-06)

**Second batch: retire 11 of the 18 “weak-assertion” tests in
`src/frontend/core/parser/pratt/tests/nud.rs` and keep 7** (a single directory cluster = the Pratt
prefix-parsing module; criterion = all **three gates fail** under Part Seven of coding-rules: no
clause gate, no history gate, and only weak assertions such as `is_some()` / `is_none()` in the
body—neither binding power nor the parsing result is pinned down).

The difference from the first batch must be stated explicitly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion
increment,” not “no assertions.” Every entry selected for removal identifies a **replacement
coverage test name at the unit-test level in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are recorded in the commit message (Task 0.6, second
  test-retirement batch). There are two categories of reason for keeping them: **the proof gate
  applies** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  sole unit-level walkthrough points for the corresponding facts, and no second unit test in the
  repository observes them), and **the history gate applies** (`break_removed` / `continue_removed`
  name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls back the whole batch.

## Generator Correction (0.6-13)

**`body_span` truncates the function body when it encounters braces inside literals — fixed.**

The old implementation located function bodies by balancing braces without distinguishing real code
from braces in strings, character literals, or comments. Source forms such as `tokenize("{")` are
common in Rust, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was previously truncated at the end of the file, causing the “assertion
summary” to capture the remainder of the file (`matchesx11 assertx24 …`) and the entry to be
classified as “pending adjudication” rather than “retirement candidate”—a **misclassification**.

Fix: add `mask_noncode`, replacing the contents of string literals, character literals, line
comments, block comments (including nested ones), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, so line and row counts do not change), and then
balance the braces. **The mask is used only to find function-body boundaries**; assertion statistics
and the history gate still read the original source, and the criteria themselves have not been
relaxed. `--selftest` gained four cases (paired and unpaired braces in ordinary strings, braces in
raw strings and block comments, and braces in character literals), each followed by a sentinel test.
The old implementation selected the wrong boundary in all four cases; the new implementation selects
the correct one.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (old implementation: balance raw braces; new implementation: balance after masking). An
entry is affected if the boundaries differ. The old implementation selected the wrong boundary for
**11** of the repository’s 3413 tests:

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

### Before/After Classification Differences: 2

Of the other 9, **8 affected only the “assertion summary” column** (their classification did not
change), and **1 did not change even the summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, which contained no assertion keyword). The
individual summary changes for the 8 entries are recorded in the commit message.

| Test Name                   | File                                          | Old Classification                          | New Classification                              | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / pending adjudication | Pending adjudication / **retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and function body contain no `§` section number and no issue/regression/defect/incident ⇒ both the clause and history gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / keep                              | Clause / **pending review**                     | The old implementation truncated the function body at the end of the file and swallowed text containing “regression / defect / incident,” incorrectly hitting the history gate; the real function body contains no such text ⇒ the history gate no longer applies. The file header contains verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation was not confirmed by the sample audit ⇒ pending review |

The distribution changed accordingly: clause 1713 → 1714 · history 314 → 313 · keep 776 → 775 ·
pending review 2121 → 2122 · pending adjudication 412 → 411 · retirement candidate 104 → 105. **The
repository-wide `#[test]` count did not change (3413)**—this round changed only the implementation
of the criteria, not any tests.

## Third Retirement Batch (Executed on 2026-11-07)

**Third batch: adjudicate the 5 retirement candidates under `src/middle/passes/codegen/tests/`
individually, retiring 2 and keeping 3.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates fail** under Part Seven
of coding-rules.)

This batch follows the **keep criterion** established by the preceding batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests are at
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **word for word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments and the function name): both consist of `run_fixture()` + `assert_slot_is_42(&interp)`.
    Its doc comment claims to verify that “the `execute_module` entry path returns non-Void,” but
    the body never observes the return value of `execute_module` (`run_fixture` discards it with
    `.expect(...)`)—the claimed intent is not implemented, and the function body is a pure duplicate
    ⇒ zero criterion increment. Replacement coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strict
    coverage: a positive lookup (`lookup("a").is_some()`), a negative lookup
    (`lookup("b").is_none()`), the `scope_level` count, and the inserted `Symbol` shape
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this entry). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” follow
    the same path in `SymbolScopeManager::lookup` (walk each `scope.get(name)` until a match is
    found; otherwise return `None`) ⇒ zero increment from this entry. Replacement coverage =
    `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    “not use serialization and connect directly to execution” (the serialized variant is a different
    path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate
    overflow checks and does not cover this function; no other test in the repository makes `to_reg`
    go out of range). `is_err()` is a discriminating assertion (removing the guard would make the
    test red), not merely proof that the code did not panic.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls back the whole batch.

### Census Blind Spot Found in This Batch (**Fixed in 0.6-15**, see “Generator Criterion Correction” below)

The census’s recognition of “delegated assertions” used `\b(assert|check)[A-Za-z_]*\s*\(` and
therefore **could not match helper names containing digits**: because `[A-Za-z_]*` excludes digits,
a call such as `assert_slot_is_42(&interp)` was not recognized as an assertion, and 2 of the 5
candidates in this batch were incorrectly classified as “no assertions in the body.”

After all 15 “fails all” entries were manually reviewed (by allowing digits in helper names and
additionally recognizing the `match` + `panic!` form), **4 did in fact contain assertions**—3 used
the numeric helper names above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but the test does assert). The remaining 11 genuinely contain no
assertions.

**Taking these 4 entries directly based on the machine’s “fails all” classification would
incorrectly delete tests that contain criteria**—the manual adjudication in this batch prevented
that; the generator-side fix appears in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criteria blind spots have been fixed: digits in helper names and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411); it
changes only how the generator recognizes whether a test body contains assertions.

### What Was Fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as having “no assertions in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is in
   one of the match arms and is not lexically visible as an `assert!` macro (test-specification rule
   6.1 requires `assert!(matches!(...))`, but existing code contains this form). Recognition works
   by scanning the expression after the `match` keyword up to the first `{`, determining the block
   boundary through **brace balancing**, and requiring `panic!(` within that block. **The decision
   is made on masked lines**—braces in strings and comments do not participate in balancing, and
   `panic!` in a comment is not treated as an assertion.

### Classification Differences: 3 (the gate and disposition changed)

| Test Name                                           | File                                           | Old Classification               | New Classification                          | Basis                                                                                                                                                                                                                                                                 |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all / retirement candidate | Pending adjudication / pending adjudication | The body contains `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not adjudicate its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all / retirement candidate | Pending adjudication / pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and the old pattern could not match it; it is now recognized as an assertion                                                                                              |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all / retirement candidate | Pending adjudication / pending adjudication | Same as above (the serialization-roundtrip entry)                                                                                                                                                                                                                     |

Another **77 entries changed only the “assertion summary” column** (their gate and disposition did
not change): most summaries gained `match_panicxN` (the body contains the `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs` and 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “fails all” tier**: this tier is the machine’s **confident
verdict** (no assertions in the body), and its criterion is a hard requirement. A “retirement
candidate” is only a pool awaiting manual review; the size of that pool is not a verdict. All other
classifications, including the weak-assertion pool, therefore continue to use the original criteria.
Result: gate “fails all” 14 → 11 · pending adjudication 923 → 926; disposition “retirement
candidate” 103 → 100 · pending adjudication 411 → 414.

### Manual Review of the Existing 11 “Fails All” Entries

After reading all 11 repository-wide “fails all” entries in the original source, **all 11 genuinely
contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and no
`#[should_panic]`):

| Test Name                                       | File                                            | What the Body Actually Does                                                                     | Review Conclusion                                            |
| ----------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs | 5 `.expect(...)` calls; only ensures that it does not crash                                     | Genuinely no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/reducer.rs   | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs   | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs   | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs   | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs   | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs            | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs            | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs            | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                       | Constructs the lsp / repl and discards them (inside the wasm32 cfg gate)                        | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                       | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were classified as
“keep” in the 0.6-11a decision table because **no replacement coverage could be identified**; the
conclusions of this review agree with that decision.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were selected from the 88 “newly recognized as assertions” using a fixed seed
(20261107), and their original source was reviewed to confirm that they really assert:

| Spot-Check Entry                                            | File                                                 | Assertion in the Original Source                                                                                                                 |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matched arm, with `panic!("Expected AssocType")` if there is no match                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matched arm, with `panic!("expected InvalidPackage, got …")` if there is no match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing constraint types in the matched arm, with `panic!("不是 Dynamic 变体…")` if there is no match                          |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matched arm, with `panic!("Expected TokensDelta variant")` if there is no match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matched arm verify the error code and message, with `panic!("不是 Disproved…")` if there is no match |

All 5 assert a concrete value or variant (replacing the implementation with another correct path
would make them red)—**the relaxation did not go too far**. Reverse controls were also added to
`--selftest`: a `match` with no `panic!`, and a `panic!` that appears only in a comment; neither may
be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

Roll the generator back to the old implementation (`HELPER_RE` without digits + `match` + `panic!`
recognition disabled), and all newly added `--selftest` cases **fail**, producing exit code 1; the
new implementation passes all of them.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores the entire
state.

## Fourth Retirement Batch (Executed on 2026-11-07)

**Fourth batch: retire 1 of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend’s test directories) and keep 9** (a single
directory cluster; three files were read together before adjudication: 4 entries in
`tests/bytecode_load.rs` · 2 in `tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criterion = the
**three gates** in Part Seven of coding-rules; keep criterion = “A unit-level observation point can
only be replaced by another unit test; corpus/integration tests are at the process-boundary layer”;
**deletion must identify a concrete replacement coverage test name, and an entry is kept if no
replacement can be identified or the source cannot be understood**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step, then
  obtain `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning down the position at the top of the
  stack), whereas the listed test only asserts `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one, they are
  individually the **sole unit-level observation point** for some property (the separate branches
  for the load magic number/version, the YXBC routing layer, the two sides of Weak Some/None,
  stepping with no frames, `step_out` popping the stack, and running to completion leaving the stack
  empty). No unit test that could replace them could be identified ⇒ they are kept under the hard
  requirement. The individual bases are recorded in the commit message (the decision table is not
  included in this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominating test, `test_capture_stack_during_execution`, passes in
  isolation. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 · clause 1713 ·
  history 313 · proof 447 · fails all 11 · pending review 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls back the whole batch.

## Fifth Retirement Batch (Executed on 2026-11-07)

**Fifth batch: mechanically retire 1353 unit tests using the rule “for the same symbol and result
category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were changed;
not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without arguing each entry individually)**: for the same symbol
  under test and the same assertion-result category, keep only the entry with the strongest
  assertion and remove the others.
  - Symbol under test = a repository symbol called in the test body (including one level passed
    through a helper in the same file); when multiple symbols are reached, classify by the **primary
    symbol** (the first repository call). Symbols are qualified by repository path and are not
    merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only `ok` / only `err` / only `should_panic`.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or `match` + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries in a group have equal strength,
    keep the first one to appear in the file.
  - If a test asserts multiple categories (and the primary category cannot be determined), **keep
    it** and do not guess.
- **Three exceptions (not one entry was removed)**: ① the name or comment explicitly cites `issue #`
  / regression / defect / incident (the history gate); ② a symbol has only one test (removing it
  would leave no unit-level observation point); ③ a `#[should_panic]` test is the symbol’s only
  `should_panic` use. **Zero of the 313 history-gate entries or 11 zero-assertion entries were
  retired.**
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  1353 lines and `+#[test]` 0 lines. Census by gate (current values after the sample audit was
  repealed in 0.6-19): clause 808 · history 313 · proof 424 · pending adjudication 499 · fails
  all 11. Census by disposition (current values): keep 737 · pending review 1054 · pending
  adjudication 203 · retirement candidate 61. Distribution of this batch’s retirements by gate:
  clause 902 · pending adjudication 428 · proof 23 (because 0.6-19 moved 9 entries with
  “audit-confirmed genuine support” to pending review, the current values by gate and disposition
  differ from those at the close of the fifth batch).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became unused, and fields that became obsolete were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions requiring a record**: 29 entries that the census had originally
  classified as “keep” were still deleted under this batch’s rule—23 status anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on domain
  terms such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries
  whose clauses were confirmed by the audit to provide genuine support. This batch followed the
  closed list of exceptions and did not additionally protect these two categories; to restore them,
  use this page’s keep/delete comparison table.
- **Failure and repeal of the sample audit**: the 40-entry sample was drawn from the test pool using
  a fixed seed. After the fifth batch retired 1353 entries, 38 entries in the original sample no
  longer existed, so the audit’s `--check` always reported “missing 38 entries, extra 38 entries.”
  The sample audit was repealed and deleted in 0.6-19 (the script, data file, and the generator’s
  dependency on them were all removed); see “Repeal of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls back the whole batch.

## Sixth Retirement Batch (Executed on 2026-11-26)

**Sixth batch: 28 tests were retired with the mechanism deleted during the rollback of the 4.9.9
narrowing round; another 4 prohibition criteria were never checked in.** This batch does not use the
three gates to decide whether tests “should be kept.” Instead, the mechanism under test was **rolled
back as a whole**: the criteria written for downstream ambiguity mechanisms (candidate-provider
priority / candidate-signature comparison / owner-compatibility inference / the IR-side
named-argument fallback / the import-name resolution point’s E5006 prohibition) were retired along
with the mechanisms themselves—without the mechanism, the tests have no subject under test. These
deletions are registered as a “batch” under coding-rules 7.3 and do not enter the
retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27 criteria for
    downstream mechanisms from the first six rounds
    - 1 criterion for alias-import named arguments). The 2 retained entries pin down the minimal fix
      for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent
    commit nor the checked-in table for that version included it. After the prohibition was
    withdrawn, there was no subject under test, so this batch does not subtract any rows from the
    checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture’s behavior
    no longer holds); the same-named corpus-diff baseline entry was deleted in the same batch. The
    baseline figures are recorded separately: **relative to the direct parent commit `ac810e97`, 405
    → 404 rows** (the intermediate state had included the fixture); **relative to the pre-4.9.9
    baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries fall under the **history gate** (they pin down a
  real defect registered by 4.9.9: a cross-unit named argument could not obtain the declaration-time
  parameter name, leaving `E1014 available` empty). Among the 28 retired entries, the criteria for
  downstream mechanisms introduced in the first six rounds were mostly under the history gate, but
  the reason for deletion in this batch is **not** one of the three gates (it is not a judgment that
  they were worthless); the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments using bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Recovery**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this shape is unreachable under the public syntax and is a
  defensive guard, and the unit test prevents its accidental deletion).
- **Figures** (after this batch’s regeneration): repository-wide `#[test]` 2680 entries / 334 files;
  the previous checked-in table had 2688 entries → the current tree has 2680 entries (−8); the
  current tree has 1 entry absent from the old table, the old table has 9 entries absent from the
  current tree, and 0 entries have recomputed content for the same key.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls back the whole batch.

## Repeal of the Sample Audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “actual support rate” of clause citations, but
the keep rules after 0.6-18 no longer examine citations (they changed to “for the same symbol and
result category, keep only the strongest entry,” and the test pool shrank from 3408 to 2055). Of the
original 40-entry sample, 38 no longer existed, so the audit’s `--check` always reported “missing 38
entries, extra 38 entries”—keeping it would only produce a permanent warning. It was therefore
**repealed and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample using a fixed seed) and its JSON data file (the per-entry decisions and bases for
all 40 entries).

**The generator’s dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause citations no longer have an “audit-confirmed” tier** and always fall under “clause
/ pending review.”

**Distribution change** (not one of the repository-wide 2055 `#[test]` entries was changed; the TSV
was regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as providing
genuine support fell back to pending review); pending review 1045 → 1054; by gate: clause 811 → 808,
pending adjudication 496 → 499 (all others unchanged: history 313 · proof 424 · fails all 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls back the whole batch.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recalculate and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical decisions only, with the following boundaries stated explicitly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name lacks these two prefixes, it will be
  misclassified as having “no assertions”—the first batch of 26 entries (21 retired / 5 kept) and
  the second batch of 18 entries (11 retired / 7 kept) were manually reviewed function by function.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator extracts a function body, it
  balances braces; braces in strings, character literals, or comments can throw the balance off and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  previously truncated at the end of the file, causing the “assertion summary” to capture the
  remainder of the file and the entry to be classified as “pending adjudication” rather than
  “retirement candidate.” The generator now masks non-code regions (strings / character literals /
  line comments / block comments / raw strings) before balancing; see “Generator Correction” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as having “no assertions in the body.” At the time, 4 of the repository’s 15
  “fails all” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!` form).
  The name portion has now been relaxed to `[A-Za-z0-9_]*`, and the `match` + `panic!` form has been
  added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: every test that “fails both gates” is classified only as
  “pending adjudication” or “retirement candidate”; the generator never declares that a test “should
  be deleted.”
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (only 1%
  were measured in 0.6-2, which does not constitute a retirement surface).
- **Clause citations are always pending review**: a verifiable section number in the file header
  only means that the test “maps to a specific, identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not adjudicate whether it does, so even a
  clause-gate hit stops at “pending review,” and a human must confirm it before the test can be
  kept.

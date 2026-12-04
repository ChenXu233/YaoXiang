---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the [Part Seven of coding-rules](./coding-rules.md) **three gates (clause /
history / proof)**, producing a reproducible, item-by-item decision table. A sample audit of the
clause gate (40 entries) measured the proportion of cases that “cited a clause but could not support
the assertion” and thereby **tightened the criteria**. That audit was abolished and deleted in
0.6-19. **This page and the generator itself only read the tests and never modify them.** Test
retirement is performed in batches (one commit per batch, revertible as a whole with `git revert`),
and execution results are recorded in the batch-retirement subsections below and in commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                      |
| ----------------------------------- | -------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (2,863 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (reproducible, supports `--check` and `--selftest`)                                |

## Criteria

### Scan scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2863** (358 files) |

### Machine criteria for the three gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Meaning of a hit                                           |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause reference** appears within the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are assessed together with their parent `mod.rs`                                                                                                                                                                                                    | The test maps to a clause that can be named explicitly     |
| History gate                      | The test body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                                     | The test pins an incident that has actually occurred       |
| Proof gate                        | **Cannot be determined by machine** (“If it were replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, anything that fails both preceding gates is automatically classified as “pending judgment,” never automatically as “fails all gates.” The sole exception is a body with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending judgment” or “no assertions” can be assigned |

Reason for tightening: the 0.6-9 clause gate only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2,403 entries were classified as “keep.” The 0.6-10 measurement of a 40-entry
stratified sample found that **half of the citations could not support the assertions**
(incorrect-citation rate: 50%, 95% interval: 35%–65%). This measurement was the **direct reason for
abandoning the rule of “keep based on a citation alone.”** After tightening, only the section-number
form is accepted, and **having a citation still does not mean that the citation supports the
assertion**—all clause references stop at “pending verification.” (The sample audit was abolished
and deleted in 0.6-19: as the test pool shrank through retirement, 38 of the original samples no
longer existed, and `--check` consistently reported “missing 38, extra 38.” The conclusion is
retained, but the audit artifacts are no longer maintained.)

Reason for the file-header radius: this repository conventionally places text such as
“回归背景：issue #N” in the file header and does not repeat it in each test comment. Looking only at
a test's own comment would miss the history of an entire file (measured: 7 entries within the test's
own radius, versus 291 entries within the file-header radius).

### Categories that are never retired

The following tests are **always “kept”** and never enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surface);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and cross a process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Meaning of each disposition

| Disposition          | Meaning                                                                                                                                                                                    |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two possible reasons: the history gate is hit, or the proof gate applies (a spec-shaped directory / a current-state anchor name)                                                      |
| Pending verification | A clause is cited (with a section number, or only an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a person before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                       |
| Pending judgment     | Both gates fail, but there is a strong assertion; the machine reaches no conclusion                                                                                                        |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criterion, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                            | Count    |
| --------------------------------------------------------------- | -------- |
| Clause (with a verifiable clause reference)                     | 1071     |
| History                                                         | 630      |
| Proof (spec-shaped criterion surface / current-state anchors)   | 585      |
| Pending judgment (both gates fail; proof pending manual review) | 571      |
| Fails all gates (no assertions anywhere in the body)            | 6        |
| **Total**                                                       | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1215** | 737 (+478)                        |
| Pending verification | 1352     | 1054 (+298)                       |
| Pending judgment     | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2863** | 2055 (+808)                       |

Composition of the keeps: 1215 = 585 proof-gate entries (526 spec-shaped criterion-surface entries +
59 current-state anchors) + 630 history-gate entries. At the file level: the **clause gate covers
129 of the 358** test files.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
pre-4.9.11 inventory table (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
four genuine HKT criteria, and P3 criteria for phantom arguments, conflict sets, ignored fields,
etc.), and none were deleted. Renamed entries were recomputed under the same name. There are 2,830
rows, all recorded key by key in the TSV.

The latest full regeneration (after the 4.9.11 type-representation consolidation) produced 2,830
rows, matching the current tree key for key (`--check` exits with code 0).

### Two semantic changes introduced when tightening in 0.6-19

1. **Composition of the keeps**: 737 = 424 proof-gate entries (390 spec-shaped criterion-surface
   entries + 34 current-state anchors) + 313 history-gate entries. Of the original 2,897 entries,
   the 2,121 that had previously been kept solely because they cited a clause now fall under
   “pending verification.” After the sample audit was abolished in 0.6-19, the 9 entries that had
   been classified as “audit-confirmed as genuinely supporting the assertion” also fell under
   “pending verification”—clause references no longer have an “audit-confirmed” category.
2. **History gate 47 → 313**: these are not newly discovered histories, but **relabeled entries**.
   In 0.6-9, entries that hit both the clause and history gates were recorded under the clause gate.
   After tightening, a clause no longer automatically justified keeping the test, so the history
   gate had to capture these entries, and its count includes them. The total number of keeps is
   therefore unaffected (these tests were also kept in 0.6-9).

File-level scope at the time: of 285 test files, **136** had a verifiable section number in the file
header (the old 0.6-9 criterion identified 221).

## Reconciliation between the 0.6-19 point and the 0.6-2 survey

The 0.6-2 survey figures form the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 survey                  | Current                                                                                                                                             | Reason for the difference                                                                                                                                                                                                                                                                                                   |
| ------------------------------- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                                                                | Two entries were added after 0.6-2 (regression tests for the check criteria of E3005 and E3022), followed by deletion of 21 no-assertion tests from the first-batch list, 11 weak-assertion tests from the second-batch list, 2 from the third-batch list, 1 from the fourth batch, and 1353 from the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                                                                 | Eleven entire files were retired in the fifth batch                                                                                                                                                                                                                                                                         |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 entries                                                                                                             | The criterion was tightened from “the words appear” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and 9 more fell from “keep” to “pending verification” after the sample audit was abolished in 0.6-19                                                  |
| History signals                 | 442 entries / 148 files       | 313 entries within the gate; three radii: 7 within the test itself / 291 within the file header (38 files) / 1218 across the entire file (79 files) | The 148 files in the 0.6-2 survey cover more than the 79 files in the current whole-file radius because its vocabulary and scope were broader; the current census strictly uses the four gate-sheet signals                                                                                                                 |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                                                        | Characterization is not one of the three gates; incorporating it into a retirement conclusion would exceed the gate's authority                                                                                                                                                                                             |
| Weak assertions                 | 473 (14%)                     | See the “assertion summary” column in the TSV                                                                                                       | The counting units differ: 0.6-2 counted patterns that assert only `is_ok`/`is_some`; the current census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                                     |

## Summary of the 0.6-19 conclusions (historical)

1. **The clause gate had previously been substantially overstated**: under the old criterion, 2,403
   entries were classified as “clause/keep,” but the sample audit measured an incorrect-citation
   rate of 50% (95% interval: 35%–65%). “Citing a clause” and “the citation supporting the
   assertion” are different things; the old criterion conflated them. (The sample audit was
   abolished and deleted in 0.6-19; its conclusion is retained. See “Abolition of the sample audit”
   below for the reason.)
2. **After tightening, approximately 1,202 entries genuinely have clause support** (range:
   846–1557); the rest either require a verified citation or should be judged through the history or
   proof gate.
3. **The retirement surface is unrelated to the clause mis-citation surface**: the 136 candidates
   had nothing to do with clauses (no assertions or weak assertions). The first batch retired 21
   entries, the second retired 11, the generator correction added 1, the third batch removed 2, the
   0.6-15 criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1,
   and the fifth batch removed 1,353 by the mechanical rule of “retain only the strongest test for
   the same symbol and result category,” reducing the candidate count to 61. The fifth-batch
   retirement count by gate was: clause 902 · pending judgment 428 · proof 23 · history 0 · fails
   all gates 0—**not a single history-gate entry or zero-assertion entry was removed**.
4. **The history gate is the largest legitimate source of keeps** (313 entries): it demonstrates
   that “pinning an actual incident” is more reliable than “copying a sentence from an RFC.”

## First retirement batch (executed, 2026-11-06)

**First batch: of the 26 “no assertion” tests under `src/frontend/core/types/eval/tests/`, retire 21
and keep 5** (a single directory cluster; criterion = **all three gates fail** under Part Seven of
coding-rules: no clause gate, no history gate, and no assertions anywhere in the body). The
item-by-item decisions and “same-slot coverage” are provided by the 0.6-11a decision table (21
deletions / 5 keeps); this page does not repeat the reasons and records only the execution result.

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
- **5 kept** (the decision table could not identify replacement coverage, so they were kept as
  required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Second retirement batch (executed, 2026-11-06)

**Second batch: of the 18 “weak assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
retire 11 and keep 7** (a single directory cluster = the Pratt prefix-parsing module; criterion =
**all three gates fail** under Part Seven of coding-rules: no clause gate, no history gate, and only
weak assertions such as `is_some()` / `is_none()` in the body—neither binding power nor the parse
result is pinned).

The difference from the first batch must be made explicit: these tests **do contain assertions** and
are not empty tests. The reason for retirement is “all three gates fail + zero criterion increment,”
not “no assertions.” Every test selected for deletion names a **unit-level replacement-coverage test
in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the item-by-item reasons appear in the commit message (task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the **only
  unit-level walkthrough points** for their corresponding facts, and no second unit test in the
  repository observes them), and **the history gate applies** (`break_removed` / `continue_removed`
  name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator correction (0.6-13)

**`body_span` truncates function bodies when a literal contains braces—fixed.**

The old implementation balanced braces to extract a function body without distinguishing actual code
from braces in string / character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so the balance was thrown off and the function body was truncated. The body of
`test_prefix_info_lbrace` was once truncated at the end of the file, causing the “assertion summary”
to capture the rest of the file (`matchesx11 assertx24 …`) and the entry to be placed in “pending
judgment” rather than “retirement candidate”—**an incorrect bucket assignment**.

Fix: add `mask_noncode` to replace the contents of string literals / character literals / line
comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, so line numbers and line counts do not change), then
balance the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the history gate still read the original source, and the criteria themselves have not
been relaxed. `--selftest` gained 4 cases (paired / unpaired braces in ordinary strings, and braces
in raw strings and block comments), each followed by a sentinel test. The old implementation
extracted the wrong boundary for all 4 cases; the new implementation extracts all 4 correctly.

### Tests affected by the same bug: 11 entries

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (old implementation: balance braces directly; new implementation: balance after
masking). An entry is affected if the boundaries differ. The old implementation extracted the wrong
boundary for **11** of the repository's 3,413 tests:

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

### Bucket differences before and after the fix: 2 entries

Of the other 9 entries, **8 affected only the “assertion summary” column** (the bucket did not
change), and **1 did not even change the summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, which contained no assertion keyword). The 8
summary changes are listed item by item in the commit message.

| Test name                   | File                                          | Old bucket                          | New bucket                                  | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The actual function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; neither the file header nor the function body contains a § section number or an issue/regression/defect/incident ⇒ the clause and history gates both fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending verification**           | The old implementation truncated the body at the end of the file and swallowed text containing “regression / defect / incident,” incorrectly hitting the history gate; the actual function body contains no such wording ⇒ the history gate no longer applies. The file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation has not been confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third retirement batch (executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, judge each
item individually, retire 2, and keep 3.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = **all three gates fail** under Part Seven
of coding-rules.)

This batch follows the **keep criterion** established by the preceding batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests
operate at the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from the
    function name after comments are removed): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns a non-`Void`, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)—the stated intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strictly
    stronger coverage: a positive lookup (`lookup("a").is_some()`), a negative lookup
    (`lookup("b").is_none()`), the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this entry). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” follow
    the same path in `SymbolScopeManager::lookup` (walk each layer's `scope.get(name)` and return
    `None` when not found) ⇒ this entry adds zero increment. Replacement coverage =
    `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the **only observation point** for the path that
    bypasses serialization and connects directly to execution (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent
    overflow checks and does not cover this function; no second use case in the repository drives
    `to_reg` out of bounds). `is_err()` is a discriminating assertion (removing the guard would turn
    the test red), not merely proof that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### A census blind spot found in this batch (**fixed in 0.6-15**, see “Generator criterion correction” below)

The census's recognition of “delegated assertions” used `\b(assert|check)[A-Za-z_]*\s*\(` and
**could not match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call
such as `assert_slot_is_42(&interp)` was not recognized as an assertion— causing 2 of the 5
candidates in this batch to be misclassified as “no assertions anywhere in the body.”

After reviewing all 15 repository-wide “fails all gates” entries item by item (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 entries did in fact
contain assertions**: 3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The other 11 entries genuinely contained no
assertions.

**Treating these 4 entries as machine-classified “fails all gates” and removing them would have
deleted tests that contain criteria**—they were retained only after item-by-item human review in
this batch. The generator-side fix appears under “Generator criterion correction (0.6-15)” below.

## Generator criterion correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **retires no tests** (the repository-wide `#[test]` count remains 3411)
and changes only how the generator recognizes whether a body contains assertions.

### What was fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as having “no assertions anywhere in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is
   written in one arm, so `assert!` is not visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: scan from
   the `match` keyword to the first `{` (the scanned expression), then determine the block boundary
   by **brace balancing**. The block counts only if it contains `panic!(`. **The judgment is
   performed on masked lines**— braces in strings and comments do not participate in balancing, and
   `panic!` in a comment is not treated as an assertion.

### Bucket differences: 3 entries (the gate and disposition changed)

| Test name                                           | File                                           | Old bucket                             | New bucket                          | Basis                                                                                                                                                                                                                                                            |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not determine its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                         |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | The same applies (the serialization round-trip entry)                                                                                                                                                                                                            |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition did not
change): most summaries gained `match_panicxN` because the body contains a `match` + `panic!` form,
and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “fails all gates” category**: this category is the machine's
**confident verdict** (there are no assertions anywhere in the body), and its criterion is a hard
requirement. “Retirement candidate” is only a pool awaiting manual review; the size of that pool is
not a verdict. All other buckets, including the weak-assertion pool, therefore continue to use the
previous criteria. Result: gate fails-all 14 → 11 · pending judgment 923 → 926; disposition
retirement candidate 103 → 100 · pending judgment 411 → 414.

### Item-by-item review of the 11 remaining “fails all gates” entries

After reading the original source for all 11 repository-wide “fails all gates” entries, **all 11
genuinely contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and
no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                          |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, which only guarantee that it does not crash                          | Genuinely no assertion (only proves that it did not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertion                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` values, obtains their contexts, and discards them                 | Genuinely no assertion                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertion                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertion (only proves that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertion (only proves that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertion (only proves that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl values and discards them (within a wasm32 cfg gate)                       | Genuinely no assertion                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertion                                     |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were kept because the
0.6-11a decision table **could not identify replacement coverage**; the conclusions of this review
are consistent with that decision.

### Reverse sample: did the relaxation go too far?

Five of the 88 entries “newly recognized as assertions” were selected with the fixed seed
(20261107), and their original source was read to confirm that they genuinely assert:

| Sampled entry                                               | File                                                 | Assertion in the original source                                                                                                                               |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of the `match`, with `panic!("Expected AssocType")` in the non-matching arm                                         |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | The matching arm contains `assert!(msg.contains("src/evil.yx"))`, and the non-matching arm contains `panic!("expected InvalidPackage, got …")`                 |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | The matching arm uses `assert_eq!` to compare the constraint type, and the non-matching arm contains `panic!("不是 Dynamic 变体…")`                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | The matching arm contains `assert!(!delta.edits.is_empty())`, and the non-matching arm contains `panic!("Expected TokensDelta variant")`                       |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | The matching arm uses three `assert_eq!` / `assert!` calls to verify the error code and message, and the non-matching arm contains `panic!("不是 Disproved…")` |

All 5 assert a concrete value or concrete variant (replacing the implementation with another correct
path would turn them red)—**the relaxation did not go too far**. Reverse controls were also added to
`--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither may be
recognized as an assertion.

### The criterion has teeth (developmental proof)

When the generator is reverted to the old implementation (`HELPER_RE` without digits and with
`match` + `panic!` recognition disabled), all newly added `--selftest` cases **fail**, with exit
code 1; the new implementation passes them all.

### Rollback

The generator and the census table are in the same commit, so `git revert <sha>` restores both as a
whole.

## Fourth retirement batch (executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend's test directory), retire 1 and keep 9** (a
single directory cluster; all three files were read together before judgment:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **three gates** under Part Seven of coding-rules; keep criterion = “a
unit-level observation point can only be replaced by another unit test; corpus and integration tests
operate at the process-boundary layer”; **a deletion must identify a specific replacement-coverage
test name, and if none can be identified or the test cannot be understood, it must be kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` followed by one step
  to obtain `capture_stack`), and its assertion is **strictly stronger**: it asserts that the stack
  is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position),
  whereas the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true necessarily implies the latter ⇒ zero criterion
  increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each original source,
  each is the **only unit-level observation point** for some property (the load path's distinct
  magic-number and version branches, the YXBC routing layer, both sides of Weak's Some/None,
  stepping with no frame, step_out popping the stack, and running to completion with an empty
  stack), and no replacement unit test can be identified ⇒ keep as required. The item-by-item bases
  appear in the commit message (the decision table is not included on this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `-#[test]` on 1 line and
  `+#[test]` on 0 lines as counted by `git diff`; the dominant replacement test
  `test_capture_stack_during_execution` passes independently. Census: retirement candidate 99 → 98 ·
  pending judgment 925 → 924 · clause 1713 · history 313 · proof 447 · fails all gates 11 · pending
  verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth retirement batch (executed, 2026-11-07)

**Fifth batch: mechanically retire 1,353 unit tests under the rule “for the same symbol and result
category, retain only the strongest test”** (only unit tests under `src/**/tests/**` were changed;
not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without case-by-case justification)**: for the same symbol under
  test and the same assertion-result category, retain only the test with the strongest assertion and
  delete the rest.
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository call). Symbols are qualified by
    repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries in the same group are equally
    strong, retain the first one in the file.
  - When a test asserts multiple categories (and the primary category cannot be determined),
    **retain it**; do not guess.
- **Three exceptions (not one entry fewer)**: ① the name or comment names `issue #` / regression /
  defect / incident (history gate); ② a symbol has only one test (deleting it would leave that
  symbol with no unit-level observation point); ③ `#[should_panic]` and the symbol's only
  should_panic use case. The 313 history-gate entries and the 11 “fails all gates” entries had **0
  retirements**.
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1,353 deletions = `-#[test]` on 1,353 lines
  and `+#[test]` on 0 lines as counted by `git diff`. Census by gate (current values after the
  0.6-19 abolition of the sample audit): clause 808 · history 313 · proof 424 · pending judgment 499
  · fails all gates 11. Census by disposition (current values): keep 737 · pending verification 1054
  · pending judgment 203 · retirement candidate 61. The fifth batch's retirement count by gate was:
  clause 902 · pending judgment 428 · proof 23 (0.6-19 reclassified the 9 entries that had been
  “audit-confirmed as genuinely supporting the assertion” under pending verification, so the current
  values by gate and disposition differ from those at the time the fifth batch was closed).
- **Cleanup following deletions**: helpers used only by deleted tests, imports that became unused,
  and structure fields that became obsolete were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries that the census originally
  classified as “keep” were still deleted by this batch's rule—23 current-state anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain
  terms** such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6
  entries whose clause support had been audit-confirmed as genuine. This batch followed the closed
  three-exception list on the gate sheet and did not additionally protect these two categories; to
  restore them, use the keep/delete comparison table on this page.
- **Failure and abolition of the sample audit**: the 40-entry sample was drawn from the test pool
  with a fixed seed. After the fifth batch's retirement, 38 of the original samples no longer
  existed, so the audit's `--check` consistently reported “missing 38, extra 38.” The sample audit
  was abolished and deleted in 0.6-19 (the script, data file, and the generator's dependency on it
  were all removed); see “Abolition of the sample audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth retirement batch (executed, 2026-11-26)

**Sixth batch: mechanism rollback from the 4.9.9 narrowing round—retire the 28 tests deleted with
the mechanism; the 4 prohibition-criterion entries had never been admitted to the inventory.** This
batch does not use the three gates to decide whether a test should be kept. Instead, the mechanism
under test was **rolled back as a whole**. The criteria written in the first six rounds before 4.9.9
for the downstream-ambiguity mechanism (candidate-provider priority / candidate-signature comparison
/ owner-compatibility inference / IR-side named-argument fallback / the E5006 import-name-resolution
prohibition) were retired along with the mechanism: the mechanism no longer exists, so the tests
have no subject under test. These deletions are recorded as a “batch” under coding-rules 7.3 and do
not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deletions: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: the 4 E5006 prohibition-criterion entries were
    retired with the entire file—the file existed only in the intermediate 4.9.9 commit and appeared
    in neither the parent commit's nor that version's inventory table. After the prohibition was
    withdrawn, there was no subject under test, so this batch does not decrement the inventory
    table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture behavior
    no longer holds); the corpus differential-baseline entry with the same name was deleted in the
    same batch. The baseline is recorded separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had contained the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **history gate** (they pin a real defect
  registered in 4.9.9: a cross-unit named argument could not obtain the declaration-phase parameter
  name, leaving `E1014 available` empty). Although most of the 28 retired entries were originally
  history-gate entries, the reason for their deletion is **not** the three gates (they were not
  judged worthless); the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver-level + 5 integration-level) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable in the public syntax and is a
  defensive guard whose unit test merely prevents accidental deletion).
- **Figures** (after this batch's regeneration): repository-wide `#[test]` 2680 entries / 334 files;
  the previous inventory table had 2688 entries → the current tree has 2680 entries (−8); the
  current tree has 1 entry absent from the old table, and the old table has 9 entries absent from
  the current tree; 0 same-key rows changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Abolition of the sample audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “true support rate of clause references,” but
after 0.6-18 the keep rule no longer considers references (changed to “for the same symbol and
result category, retain only the strongest test”; the test pool shrank from 3408 to 2055). Of the
original 40 samples, 38 no longer exist, so the audit's `--check` consistently reports “missing 38,
extra 38”—retaining it would only cause a permanent alarm. It was therefore **abolished and
deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (40 item-by-item decisions and their
bases).

**Synchronizing the generator**: the generator previously read that JSON and classified
“audit-confirmed as genuinely supporting the assertion” as “clause gate + keep.” That branch has
been removed—**clause references no longer have an “audit-confirmed” category** and always fall
under “clause / pending verification.”

**Distribution change** (all 2055 repository-wide `#[test]` entries are **unchanged**; the TSV was
regenerated): keep 746 → 737 (−9: the 9 entries previously audit-confirmed as genuinely supporting
the assertion fell back to pending verification); pending verification 1045 → 1054; by gate: clause
811 → 808, pending judgment 496 → 499 (the others are unchanged: history 313 · proof 424 · fails all
gates 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Rerunning and self-checking

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (both runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: check whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical judgment only, and states its boundaries accurately:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with either prefix, it is
  misclassified as “no assertions”—the first batch's 26 entries (21 retired / 5 kept) and the second
  batch's 18 entries (11 retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator extracts a function body by
  balancing braces, braces in string / character literals and comments throw the balance off,
  truncating the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated at the end of the file, causing the “assertion summary” to capture the rest of the
  file and the entry to be placed in “pending judgment” rather than “retirement candidate.” The
  generator now masks non-code regions (string / character literals / line comments / block comments
  / raw strings) before balancing; see “Generator correction” below.
- **Recognition of delegated assertions (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so a call such as
  `assert_slot_is_42(&interp)` was not recognized as an assertion, and tests containing such a call
  were misclassified as having “no assertions anywhere in the body.” At the time, 4 of the
  repository's 15 “fails all gates” entries were measured to contain assertions (3 numeric helpers +
  1 `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator criterion correction”
  below.
- **The proof gate is not judged**: every test that “fails both gates” falls only under “pending
  judgment” or “retirement candidate”; the generator never declares that a test “should be deleted.”
- **No deduplication across files**: completely duplicate tests are not identified in this table
  (0.6-2 measured this at only 1%, so it does not constitute a retirement surface).
- **Every clause reference remains pending verification**: a verifiable section number in the file
  header only means that “the test maps to a clause that can be named explicitly”; it does not mean
  that the citation supports the assertion. The machine does not determine whether it does, so even
  a clause-gate hit stops at “pending verification” and must be verified by a person before the test
  can be kept.

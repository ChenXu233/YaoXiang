---
title: 'Test Three-Gate Census'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Test Three-Gate Census

This page mechanically classifies every `#[test]` in the repository according to the **three gates
(clause / incident history / proof)** in [Part Seven of coding-rules](./coding-rules.md), producing
a rerunnable, per-test decision table. **This page and the generator itself are read-only and do not
modify tests**; test retirement is executed in batches (one commit per batch, with each batch
revertible as a whole via `git revert`), and the results are recorded in the retirement subsections
and commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                           |
| ----------------------------------- | --------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2,862 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable; supports `--check` and `--selftest`)                       |

## Criteria

### Scan Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2862** (357 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                            | Meaning of a Hit                                                   |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | The first 25 lines of the file header contain a **verifiable reference**: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are inspected together with their parent `mod.rs`                                                                                                                                                                                                                  | The test maps to an identifiable clause                            |
| Incident-history gate             | The test function body, function doc comment, or **file header** (`//! 回归背景：issue #226`, for example) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                | The test pins an incident that has actually occurred               |
| Proof gate                        | **Cannot be determined mechanically** (“Would it fail with a different but correct replacement implementation?” requires human judgment). Therefore, anything that misses the first two gates falls into “pending judgment” and is not automatically classified as “passes neither”; the only exception is **not a single assertion in the body** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be classified as “pending judgment” or “no assertions” |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain the word
`§`, `RFC`, or `SPEC`**, so 2,403 tests were classified as “keep.” The 0.6-10 stratified sample of
40 tests found that **half of the citations could not support the assertions** (mis-citation rate:
50%; 95% interval: 35%–65%)—this was the **direct reason for abandoning “keep based on a single
citation.”** After tightening, only the section-number form is accepted, and **having a citation
still does not mean that the citation supports the assertion**—all clause citations stop at “pending
verification.” (The sample audit was abolished and removed in 0.6-19: as the audit pool shrank along
with test retirement, 38 of the original samples no longer existed, and `--check` consistently
reported “missing 38, extra 38.” The conclusion is retained, but the audit artifacts are no longer
maintained.)

Rationale for the file-header radius: this repository's convention is to put “regression background:
issue #N” in the file header rather than repeat it in comments for individual tests; looking only at
each test's own comments would miss the file's entire incident history (measured: 7 entries at the
test's own radius, 291 at the file-header radius).

### Categories Never Marked for Retirement

The following tests are **always “keep”** and do not enter the retirement-candidate pool:

- Corpus `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criteria surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing process boundaries);
- Status anchors whose test names contain `unchanged`, `anchor`, `guard`, `preserv`, or `baseline`.

### Semantics of Disposition

| Disposition          | Meaning                                                                                                                                                                                  |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: incident-history gate hit, or proof gate (spec-shaped directories / status-anchor names)                                                                                 |
| Pending verification | Cites a clause (with a section number, or an entire RFC without a section number), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | Misses both gates and has only weak assertions (or no assertions) in its assertion surface—a candidate is not a verdict, and the proof gate still requires manual review                 |
| Pending judgment     | Misses both gates but has strong assertions; the machine reaches no conclusion                                                                                                           |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init-test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria, and repair round 2)

> This section's figures are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                   | Count    |
| ---------------------------------------------------------------------- | -------- |
| Clause (verifiable reference present)                                  | 1068     |
| Incident history                                                       | 631      |
| Proof (spec-shaped criteria surface / status anchors)                  | 585      |
| Pending judgment (misses both gates; proof gate awaits human judgment) | 572      |
| Passes neither (no assertions in the body)                             | 6        |
| **Total**                                                              | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1216** | 737 (+479)                        |
| Pending verification | 1301     | 1054 (+247)                       |
| Pending judgment     | 272      | 203 (+69)                         |
| Retirement candidate | 73       | 61 (+12)                          |
| **Total**            | **2862** | 2055 (+807)                       |

Composition of kept tests: 1216 = proof gate 585 (spec-shaped criteria surface 526 + status
anchors 59) + incident-history gate 631. File-level figures: among 357 test files, the **clause
gate** covers **127**.

Regeneration reconciliation (after 4.9.11 type-representation closure): compared with the pre-4.9.11
inventory table (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards, 4 genuine HKT
criteria, and P3 criteria such as phantom arguments, conflict sets, and ignored fields), and 0 were
deleted; renamed entries are recalculated under the same names. There are 2,830 rows, with every key
recorded in the TSV.

The latest full regeneration (after 4.9.11 type-representation closure) produced 2,830 rows and
matches the current tree key by key (`--check` exits with 0).

### Two Criteria Changes at 0.6-19

1. **Composition of kept tests**: 737 = proof gate 424 (spec-shaped criteria surface 390 + status
   anchors 34) + incident-history gate 313. Of the original 2,897, the 2,121 tests that were “kept
   based on a single citation” now fall under pending verification (after the sample audit was
   abolished in 0.6-19, another 9 tests that had been classified as “keep because the audit
   confirmed genuine support” also moved to pending verification—clause citations no longer have an
   “audit-confirmed” category).
2. **Incident-history gate 47 → 313**: this is not newly added incident history, but
   **relabeling**—in 0.6-9, cases that hit both the clause and incident-history gates were recorded
   as clause hits; after tightening, a clause hit no longer automatically means “keep,” so these
   cases must be caught by the incident-history gate and are therefore included in its count. The
   total number of kept tests is unaffected (this batch was also classified as “keep” in 0.6-9).

File-level figures at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. The reasons for each difference
are listed below:

| Item                            | 0.6-2 Survey                  | Current                                                                                                                                                    | Reason for the Difference                                                                                                                                                                                                                                                                                 |
| ------------------------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                                                                       | 2 were added after 0.6-2 (the E3005 and E3022 check-criteria regression tests), then 21 no-assertion tests were deleted under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third-batch list, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                                                                        | The fifth batch removed 11 entire files                                                                                                                                                                                                                                                                   |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 entries                                                                                                                    | The criterion was tightened from “the word appears” to “a section number `§<数字>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and after the 0.6-19 sample-audit abolition, another 9 moved from “keep” to pending verification                                      |
| Incident-history signals        | 442 entries / 148 files       | 313 entries within the gate; three radii: 7 at the test's own radius / 291 at the file-header radius (38 files) / 1218 at the whole-file radius (79 files) | The 148 files in the 0.6-2 survey are broader than the current whole-file radius of 79 files, and its vocabulary and scope are broader; the current calculation strictly follows the four signals specified by the task card                                                                              |
| Characterization strong signals | 1176 (34%) / 631 strong (18%) | Not tested                                                                                                                                                 | Characterization is not one of the three gates; mixing it into the retirement conclusion would exceed the gate's authority                                                                                                                                                                                |
| Weak assertions                 | 473 (14%)                     | See the TSV “assertion summary” column                                                                                                                     | The counting units differ: 0.6-2 counted the pattern that asserts only `is_ok`/`is_some`; the current calculation uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                            |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2,403
   tests were classified as “clause/keep.” The sample measured a 50% mis-citation rate (95%
   interval: 35%–65%)—a “citation” and a “citation that supports the assertion” are different
   things, and the old criterion treated them as the same. (The sample audit was abolished and
   removed in 0.6-19; its conclusion is retained. See “Abolition of the Sample Audit” below for the
   removal rationale.)
2. **After tightening, approximately 1,202 tests genuinely have clause support** (range: 846–1557).
   The rest either await verification or should have been judged under the incident-history or proof
   gate in the first place.
3. **The retirement surface is unrelated to clause mis-citations**: the 136 candidates had nothing
   to do with clauses (they had no assertions or only weak assertions). The first batch retired 21
   tests, the second retired 11, a generator correction added 1, the third batch subtracted 2, the
   0.6-15 criterion correction subtracted 3, the redundancy scan subtracted 1, the fourth batch
   subtracted 1, and the fifth batch subtracted 1353 (using the mechanical rule of keeping only the
   strongest test for the same symbol and result category), reducing the candidates to 61. The fifth
   batch's retirements by gate were: clause 902 · pending judgment 428 · proof 23 · incident history
   0 · neither 0—**not one incident-history test or zero-assertion test was removed**.
4. **The incident-history gate is the largest legitimate source of kept tests** (313 entries): it
   demonstrates that “pinning a real incident” is more reliable than copying a sentence from an RFC.

## First Retirement Batch (Executed, 2026-11-06)

**First batch: 21 of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/` were
retired, and 5 were kept** (single directory cluster; criteria = **all three gates in Part Seven of
coding-rules fail**: no clause gate, no incident-history gate, and no assertions in the body). The
per-entry decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21
deletions / 5 retentions). This page does not repeat the reasons and records only the execution
result.

- **21 tests retired** (`normalizer.rs`: 2; `reducer.rs`: 19): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 tests kept** (the decision table could not identify replacement coverage, so they were
  retained under the hard requirement): `test_normalizer_context`,
  `test_type_computer_new_and_with_config`, `test_type_computer_compute_type_ref`,
  `test_reducer_reduce_type_ref_with_alias_chain`, `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: 11 of the 18 “weak assertions” tests in
`src/frontend/core/parser/pratt/tests/nud.rs` were retired, and 7 were kept** (single directory
cluster = the Pratt prefix-parsing module; criteria = **all three gates in Part Seven of
coding-rules fail**, and the body contains only weak assertions such as `is_some()` / `is_none()`—it
pins neither binding power nor the parse result).

The difference from the first batch must be stated clearly: these tests **contain assertions** and
are not empty tests. They are retired because “all three gates fail + zero incremental criterion
coverage,” not because they “contain no assertions”—each test selected for deletion identifies a
**unit-level replacement coverage test name in the same module**.

- **11 tests retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, and `test_grouped_expr` / `test_tuple` / `test_list_literal` / `test_list_empty`
  / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 tests kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the per-test reasons are in the commit message (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate holds** (the first
  three, along with `test_prefix_info_at` / `test_prefix_info_eof`, are the **unit-level**
  walkthrough points for their respective facts, and the repository has no second unit test that
  observes them), and **the incident-history gate holds** (`break_removed` / `continue_removed`
  explicitly cite #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies at braces inside literals—this has been fixed.**

The old implementation balanced braces without distinguishing real code from string/character
literals or comments. Expressions such as `tokenize("{")` are common in Rust source, so balancing
was pulled off course and the function body was truncated: the body of `test_prefix_info_lbrace` was
truncated at the end of the file, causing the “assertion summary” to capture the remainder of the
file (`matchesx11 assertx24 …`) and the test to be binned as “pending judgment” rather than
“retirement candidate”—**the wrong bin**.

Fix: add `mask_noncode` to replace the contents of string literals / character literals / line
comments / block comments (including nested ones) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces first (newlines are preserved, and line numbers and line counts do not
change), and only then balance the braces. **The mask is used only to locate function-body
boundaries**; assertion statistics and the incident-history gate still read the original text, so
the criteria themselves have not been relaxed. `--selftest` adds 4 cases (paired and unpaired braces
in ordinary strings, braces in raw strings and block comments, and braces in character literals),
each followed by a sentinel test—the old implementation selected the wrong boundary in all 4 cases,
while the new implementation selects all of them correctly.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (old implementation: balance braces directly; new implementation: balance after
masking). Entries with different boundaries are affected. Of 3,413 tests in the repository, the old
implementation selected the wrong boundary for **11**:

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

### Binning Differences Before and After the Fix: 2

Of the other 9 entries, **8 affect only the “assertion summary” column** (their bin is unchanged),
while **1 does not change even the summary** (`test_fstring_close_brace_escape_preserved_raw`: the
old implementation omitted the closing `}` line, which contains no assertion keyword). The 8 summary
changes are listed individually in the commit message.

| Test Name                   | File                                          | Old Bin                             | New Bin                                     | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The actual function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the function body has a `§` section number or an issue/regression/defect/incident reference ⇒ neither the clause gate nor the incident-history gate passes, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                           |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending verification**           | The old implementation truncated the function body at the end of the file, swallowing text containing `回归 / 缺陷 / 事故` and incorrectly classifying it under the incident-history gate; the actual function body contains no such wording ⇒ the incident-history gate no longer holds; the file header has verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but this was not confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept.** (single directory cluster = the `middle::passes::codegen` module under
test; criteria = **all three gates in Part Seven of coding-rules fail**.)

This batch follows the keep criterion established by the previous batch: a unit-level observation
point can only be replaced by another **unit test**; corpus and integration tests are at the
process-boundary layer and cannot replace a unit observation point.

- **2 tests retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **byte-for-byte
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from the
    function name after comments are removed): both use `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the "`execute_module` entry
    path returns non-Void," but the body never observes `execute_module`'s return value
    (`run_fixture` discards it via `.expect(...)`)—the claimed intent was not implemented, and the
    function body is a pure duplicate ⇒ zero incremental criterion coverage. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strict
    coverage: positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “a name cannot be found after it is
    popped” follow the same path in `SymbolScopeManager::lookup` (walk each layer's
    `scope.get(name)`; if not found, return `None`) ⇒ this test adds no coverage. Replacement
    coverage = `test_scope_nesting`.
- **3 tests kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that “does
    not go through serialization for direct execution” (the serialized variant is a different path),
    and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the `id > 255`
    rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate overflow checks
    that do not cover this function, and no second test in the repository makes `to_reg` overflow).
    `is_err()` is a discriminating assertion (removing the guard would make it fail), not merely a
    proof that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

### Census Blind Spot Found in This Batch (**fixed in 0.6-15**; see “Generator Criteria Correction” below)

The census's “delegated assertion” recognition pattern, `\b(assert|check)[A-Za-z_]*\s*\(`, **could
not match helpers with digits in their names**: `[A-Za-z_]*` does not include digits, so a call such
as `assert_slot_is_42(&interp)` is **not recognized as an assertion**— as a result, 2 of the 5
candidates in this batch were incorrectly binned as “no assertions in the body.”

After reviewing all 15 repository-wide “passes neither” entries (by allowing digits in helper names
and additionally recognizing the `match` + `panic!` form), **4 actually contain assertions**—3 use
the numeric helpers described above, and 1 is `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does in fact assert). The other 11 truly contain no
assertions.

**Directly removing these 4 based on the machine's “passes neither” verdict would wrongly delete
tests with criterion coverage**—the manual per-test review in this batch prevented that; the
generator-side fix is described under “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411);
it changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Delegated assertion names now permit digits**: `\b(assert|check)[A-Za-z_]*\s*\(` →
   `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could not match helper names such as
   `assert_slot_is_42(&interp)`, so a test containing such a call was treated as having “not a
   single assertion in its body.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is in one
   of the arms, and `assert!` is not visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code has this form). Recognition method: scan the
   expression from the `match` keyword to the first `{`, use **brace balancing** to determine the
   block boundary, and count it only if `panic!(` appears inside the block. **The decision is made
   on masked lines**— braces in strings and comments do not participate in balancing, and `panic!`
   in a comment is not treated as an assertion.

### Binning Differences: 3 (the gate and disposition changed)

| Test Name                                           | File                                           | Old Bin                               | New Bin                             | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Passes neither / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Passes neither / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the old pattern could not match the helper name containing digits; it is now recognized as an assertion                                                                                         |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Passes neither / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization-roundtrip test)                                                                                                                                                                                                           |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition are
unchanged): most gained an extra `match_panicxN` (the body contains the `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs` and 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “passes neither” category**: this category is the machine's
**confident verdict** (not a single assertion in the body), and its criterion is a hard requirement;
“retirement candidate” is only a pool awaiting manual review, so the pool's size is not a verdict.
Therefore, all other bins—including the weak-assertion pool—continue to follow the original
criteria. Result: gates—passes neither 14 → 11 · pending judgment 923 → 926; dispositions—retirement
candidate 103 → 100 · pending judgment 411 → 414.

### Existing “Passes Neither” Entries: 11: Per-Test Review Conclusions

After reading the original source of all 11 repository-wide “passes neither” entries, **all 11 truly
contain no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!` form, and
no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, guaranteeing only that it does not crash                             | Truly no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Truly no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the lsp / repl and discards them (inside the wasm32 cfg gate)                        | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the 4 tests in reducer.rs) were classified as retained
in the 0.6-11a decision table because **no replacement coverage could be identified**; this review
reaches the same conclusion.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were selected from the 88 entries “newly recognized as assertions” using the fixed seed
(20261107), and their original source was read to confirm that they really assert:

| Spot-Checked Entry                                          | File                                                 | Assertion in the Source                                                                                                           |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; otherwise `panic!("Expected AssocType")`                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; otherwise `panic!("expected InvalidPackage, got …")`                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type; otherwise `panic!("不是 Dynamic 变体…")`                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; otherwise `panic!("Expected TokensDelta variant")`                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message; otherwise `panic!("不是 Disproved…")` |

All 5 assert a concrete value or concrete variant (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The negative controls were also
added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither
may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator is rolled back to the old implementation (`HELPER_RE` without digits + `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **fail**, and the exit code
is 1; the new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores both as a whole.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend's test directory), 1 was retired and 9 were
kept** (single directory cluster; all three files were read together before deciding:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criteria = the **three gates** in Part Seven of coding-rules; keep criterion = “a
unit-level observation point can only be replaced by another unit test; corpus and integration tests
are at the process-boundary layer”; **deletion must identify a specific replacement-coverage test
name, and if it cannot be identified or understood, the test must be kept**.

- **1 test retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one additional step,
  then obtain `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the
  stack is non-empty and that `stack[0].function_name == "main"` (pinning the top position), whereas
  the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero incremental criterion
  coverage.
- **9 tests kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one, each is the
  **unique unit observation point** for some property (the distinct load magic-number/version
  branches, the YXBC routing layer, both sides of Weak's Some/None behavior, stepping with no frame,
  `step_out` popping the stack, and the stack being empty after running to completion), and no unit
  test capable of replacing it could be identified ⇒ retained under the hard requirement. The
  per-test basis is in the commit message (the decision table is not included in this page).
- **Figures**: repository-wide `#[test]`: 3409 → 3408; 1 deletion = `git diff` counts 1 `-#[test]`
  line and 0 `+#[test]` lines; the dominant test `test_capture_stack_during_execution` passes on its
  own. Census: retirement candidate 99 → 98 · pending judgment 925 → 924 · clause 1713 · incident
  history 313 · proof 447 · neither 11 · pending verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: 1353 unit tests were retired using the mechanical rule “for the same symbol and
result category, keep only the strongest test”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without per-test argument)**:
  - Tested symbol = a repository-internal symbol called in the test body (including one level
    through a helper function in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository-internal call). Symbols are qualified by
    repository-internal path and are not merged across modules by bare name.
  - Result category = concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal within a group,
    keep the first one to appear in the file.
  - When a test asserts multiple categories (and the primary category cannot be determined), **keep
    it**; do not guess.
- **Three exceptions (not one was dropped)**: ① the name or comment explicitly cites `issue #` /
  regression / defect / incident (incident-history gate); ② a symbol has only one test (removing it
  would leave the symbol without a unit observation point); ③ `#[should_panic]` is the symbol's only
  should_panic use case. The 313 incident-history-gate tests and the 11 “passes neither” tests had
  **0 retirements**.
- **Figures**: repository-wide `#[test]`: 3408 → 2055; 1353 deletions = `git diff` counts 1353
  `-#[test]` lines and 0 `+#[test]` lines. Census (by gate, current values after the 0.6-19
  sample-audit abolition): clause 808 · incident history 313 · proof 424 · pending judgment 499 ·
  neither 11. Census (by disposition, current values): keep 737 · pending verification 1054 ·
  pending judgment 203 · retirement candidate 61. This batch's retirements by gate were: clause 902
  · pending judgment 428 · proof 23 (0.6-19 changed 9 entries that had been “audit-confirmed as
  genuinely supporting” to pending verification, so the current gate/disposition values differ from
  those at the fifth batch's closure).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports
  invalidated as a result, and struct fields were all removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two categories of out-of-scope deletions requiring a record**: 29 tests that the census
  originally classified as “keep” were still deleted by this batch's rule—23 status anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which are **domain-word** false
  positives, such as “guard” or “preserves”; for example, `test_while_guard_scope_balanced`) and 6
  tests whose clause support had been audit-confirmed as genuine. This batch followed the closed
  list of the three exceptions on the task card and did not add extra protection for these two
  categories; to restore them, fill them back in using this page's keep/delete comparison table.
- **Failure and abolition of the sample audit**: the 40-test sample was drawn from the test pool
  using a fixed seed. After the fifth batch's retirements, 38 of the original samples no longer
  existed, so the audit's `--check` consistently reported “missing 38, extra 38.” The sample audit
  was therefore abolished and removed in 0.6-19 (the script, data file, and generator dependency
  were all removed); see “Abolition of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: mechanism rollback for the 4.9.9 narrowing round—28 tests removed along with the
mechanism were retired, while another 4 prohibition-criterion entries were never committed.** This
batch does not use the three gates to decide whether tests “should be kept”; instead, the mechanism
under test was rolled back as a whole. The criteria written for the first six rounds of 4.9.9's
downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility reasoning / IR-side named-argument fallback / import-name-resolution E5006
prohibition) were retired along with the mechanisms—the mechanisms no longer exist, so the tests
have no object under test. Such deletions are registered as a “batch” under coding-rules 7.3 and do
not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds and 1 alias-import named-argument
    criterion). The 2 retained entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition-criterion entries were
    retired—the file existed only in an intermediate 4.9.9 commit and was absent from both the
    parent commit and that version's inventory table; after the prohibition was withdrawn, there was
    no object under test, so this batch does not decrement the inventory table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture's behavior
    no longer holds); the same-named corpus-differential baseline entry was deleted in the same
    batch. The baseline figures are stated separately: **relative to the immediate parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had included the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` fixture never entered the final
    history).
- **Which gate applies**: the 2 retained entries satisfy the **incident-history gate** (they pin a
  real defect registered in 4.9.9: cross-unit named arguments could not obtain the declared
  parameter name, leaving `E1014 available` empty); most of the 28 retired entries were also under
  the incident-history gate, but **their deletion reason is not the three gates**—it is not that
  they were judged worthless, but that the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable under the public syntax and is a
  defensive guard, so the unit test prevents accidental removal).
- **Figures** (after this batch's regeneration): repository-wide `#[test]`: 2680 entries / 334
  files; the previous inventory table had 2688 entries → the current tree has 2680 (−8); 1 entry
  exists in the current tree but not in the old table, 9 entries exist in the old table but not in
  the current tree, and 0 entries with the same key had their content recalculated.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back as a whole.

## Abolition of the Sample Audit (0.6-19)

**Basis**: the sample audit (0.6-10) measured the “real support rate” of clause citations, but after
0.6-18 the keep rule no longer considers citations (it changed to “for the same symbol and result
category, keep only the strongest test,” and the test pool shrank from 3408 to 2055). Of the
original 40 samples, 38 no longer exist, so the audit's `--check` consistently reports “missing 38,
extra 38”—keeping it would only produce a continuous alarm. It was therefore **abolished and
removed**.

**What was removed**: the sample-audit script under `scripts/dev/` (the one that reproduced the
fixed-seed sample of 40 tests) and its JSON data file (the 40 per-test decisions and their bases).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause citations no longer have an “audit-confirmed” category** and always fall under
“clause / pending verification.”

**Distribution changes** (all 2055 repository-wide `#[test]` entries are unchanged; the TSV was
regenerated): keep 746 → 737 (−9: the 9 entries previously classified as audit-confirmed genuine
support moved back to pending verification); pending verification 1045 → 1054; by gate: clause 811 →
808, pending judgment 496 → 499 (all others unchanged: incident history 313 · proof 424 · neither
11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back as a whole.

## Reruns and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs lexical classification only, and its boundaries are stated honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks these two prefixes, it will be incorrectly
  classified as having “no assertions”—the first batch of 26 (21 retired / 5 kept) and the second
  batch of 18 (11 retired / 7 kept) have each had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string / character literals and comments can throw the balance off and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated at the end of the file, causing the “assertion summary” to capture the remainder of
  the file and bin the test as “pending judgment” rather than “retirement candidate.” It now masks
  non-code regions (strings / character literals / line comments / block comments / raw strings)
  before balancing the braces; see “Generator Correction” below.
- **“Delegated assertion” recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` had a `[A-Za-z_]*` that did not include digits, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such calls were
  incorrectly classified as having “not a single assertion in the body.” At the time, 4 of the 15
  repository-wide “passes neither” entries actually contained assertions (3 numeric-helper cases + 1
  `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and `match` +
  `panic!` form recognition has been added; see “Generator Criteria Correction” below.
- **The proof gate does not decide**: any test that misses both gates falls only under “pending
  judgment” or “retirement candidate”; the generator never declares that a test “should be deleted.”
- **No cross-file deduplication**: exactly duplicate tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **All clause citations remain pending verification**: a verifiable section number in the file
  header only means that the test maps to an identifiable clause; it does not mean that the citation
  supports the assertion. The machine cannot judge whether it does, so even a clause-gate hit stops
  at “pending verification” and must be verified by a human before the test can be kept.

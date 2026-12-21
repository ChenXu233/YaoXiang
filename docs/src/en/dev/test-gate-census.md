---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every repository-wide test according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Preparatory material for WBS 0.6 “Major Cleanup”: mechanically classify every repository-wide
`#[test]` according to the three gates—clause / history / proof—in
[Part Seven of coding-rules](./coding-rules.md), producing a rerunnable per-test decision table. A
40-entry stratified sample audit of the clause gate once measured the proportion of tests that
“cited a clause but could not support the assertions” and thereby **tightened the criteria**; that
audit was repealed and deleted in 0.6-19. **This page and the generator itself are read-only with
respect to tests**; test retirement is executed in batches (one commit per batch, revertible as a
whole with `git revert`), and execution results are recorded in the batch-retirement subsections and
commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (3,654 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Definitions

### Scan Scope

Every `#[test]` in all `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Area                                                                     | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **3,654** (403 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                               | Meaning of a Hit                                                       |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause entry** appears within the first 25 lines of the file header: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                          | The test maps to an identifiable clause                                |
| History gate                      | The test body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                                 | The test pins an incident that actually occurred                       |
| Proof gate                        | **The machine cannot adjudicate it** (“If it were replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, anything that fails the first two gates falls into “pending adjudication” and is never automatically classified as “none passed”; the sole exception is a test with no assertion at all (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be classified as “pending adjudication” or “no assertions” |

Rationale for tightening: The clause gate in 0.6-9 required only that the file header **contain the
token `§`/`RFC`/`SPEC`**, resulting in 2,403 tests being classified as “Keep.” The 40-entry
stratified sample measured in 0.6-10 found that **half of the citations could not support the
assertions** (mis-citation rate: 50%, 95% interval: 35%–65%)—this measurement was the **direct
reason for abandoning the rule that a single citation was sufficient to retain a test**. After
tightening, only section-number forms are recognized, and **having a citation still does not mean
that the citation supports the assertions**—all clause citations are classified only as “pending
verification.” (The sample audit was repealed and deleted in 0.6-19: as the audit pool shrank
through test retirement, 38 entries of the original sample no longer existed, and `--check`
consistently reported “38 missing, 38 extra”; the conclusion is retained, but the audit artifacts
are no longer maintained.)

Rationale for the file-header radius: This repository’s convention is to put “regression background:
issue #N” in the file header rather than repeat it in each test comment. Looking only at each test’s
own comments would miss the history of the entire file (measured: 7 entries within the test’s own
radius, 291 entries within the file-header radius).

### Categories That Are Never Classified for Retirement

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral-criteria
  surfaces);
- Tests under `tests/integration/**`, in `tests/formatter_integration.rs`, and in
  `tests/yx_runner*.rs` (spec-shaped and crossing the process boundary);
- Tests whose names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline` (current-state
  anchors).

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                                      |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two possibilities: the history gate is hit, or the proof gate applies (spec-shaped directory / current-state-anchor name)                                                                               |
| Pending verification | The test cites a clause (with a section number, or only an entire RFC without a section number), but the citation has not been manually confirmed—it must be verified by a human before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or none)—a candidate is not a verdict; the proof gate still requires manual review                                                  |
| Pending adjudication | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                                        |

## Distribution (Current TSV)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                               | Count     |
| ------------------------------------------------------------------ | --------- |
| Clause (has a verifiable entry)                                    | 1,389     |
| History                                                            | 672       |
| Proof (spec-shaped criteria surface / current-state anchor)        | 864       |
| Pending adjudication (both gates fail; proof awaits manual review) | 723       |
| None passed (no assertions anywhere in the body)                   | 6         |
| **Total**                                                          | **3,654** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,536** | 737 (+799)                        |
| Pending verification | 1,742     | 1,054 (+688)                      |
| Pending adjudication | 301       | 203 (+98)                         |
| Retirement candidate | 75        | 61 (+14)                          |
| **Total**            | **3,654** | 2,055 (+1,599)                    |

Keep structure: 1,536 = 864 proof-gate tests (775 spec-shaped criteria surfaces + 89 current-state
anchors) + 672 history-gate tests. File-level count: among 403 test files, the **clause gate**
covers **159**.

Current full regeneration: 3,654 entries across 403 test files; per-key records are in the TSV, and
`--check` validates that this page agrees with the current tree.

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Keep structure**: 737 = 424 proof-gate tests (390 spec-shaped criteria surfaces + 34
   current-state anchors) + 313 history-gate tests. Among the original 2,897, the 2,121 tests “kept
   based on a single citation” now fall under pending verification (after the sample audit was
   repealed in 0.6-19, the 9 tests previously retained because the audit had confirmed real support
   also fell under pending verification—clause citations no longer have an “audit-confirmed” tier).
2. **History gate 47 → 313**: This does not represent new history; it is a **reclassification of
   labels**—in 0.6-9, tests that hit both the clause and history gates were recorded under the
   clause gate. After tightening, a clause-gate hit no longer automatically resulted in retention,
   so these tests had to be caught by the history gate, and their counts were included there. The
   total number kept was therefore unaffected (this batch was also classified as Keep in 0.6-9).

The file-level count at the time: among 285 test files, **136** had a verifiable section number in
their file headers (the old criterion in 0.6-9 yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 Survey                   | Current                                                                                                                                          | Reason for the Difference                                                                                                                                                                                                                                                                                               |
| ------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3,443                          | 2,055                                                                                                                                            | Two entries were added after 0.6-2 (check-criterion regression tests for E3005 and E3022); 21 assertion-free tests were then removed under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third-batch list, 1 under the fourth batch, and 1,353 under the fifth batch; net −388 |
| Number of test files            | 296                            | 285                                                                                                                                              | Eleven entire files were retired in the fifth batch                                                                                                                                                                                                                                                                     |
| Clause gate                     | 227 files (77%)                | 136 files after tightening; 808 by entry                                                                                                         | The criterion was tightened from “the token appears” to “a section number `§<数字>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and another 9 moved from “Keep” to pending verification after the sample audit was repealed in 0.6-19                                              |
| History signals                 | 442 entries / 148 files        | 313 entries within the gate; three radii: 7 within the test itself / 291 within the file header (38 files) / 1,218 across whole files (79 files) | The 148 files in the 0.6-2 survey covered a broader range than the 79 files in the current whole-file radius and used a broader vocabulary; the current survey strictly follows the four surface signals                                                                                                                |
| Characterization strong signals | 1,176 (34%) / 631 strong (18%) | Not measured                                                                                                                                     | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gate’s authority                                                                                                                                                                                                 |
| Weak assertions                 | 473 (14%)                      | See the TSV “assertion summary” column                                                                                                           | The counting units differ: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas the current survey uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                            |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: Under the old criterion, 2,403
   entries were classified as “clause/Keep.” The sample audit measured a 50% mis-citation rate (95%
   interval: 35%–65%)—“citation” and “citation supporting the assertions” are different things, and
   the old criterion treated the former as the latter. (The sample audit was repealed and deleted in
   0.6-19; its conclusion is retained, and the reason for deletion is described in “Sample Audit
   Repeal” below.)
2. **After tightening, approximately 1,202 entries genuinely had clause support** (range:
   846–1,557); the rest must either remain pending verification pending additional evidence or were
   already subject to the history or proof gate.
3. **The retirement surface was unrelated to clause mis-citations**: The 136 candidates were
   unrelated to clauses (no assertions/weak assertions). The first batch retired 21 entries, the
   second batch retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15
   criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and
   the fifth batch removed 1,353 under the mechanical rule “for the same symbol and result category,
   retain only the strongest entry,” reducing the candidates to 61. The fifth-batch retirement
   volume by gate was: clause 902 · pending adjudication 428 · proof 23 · history 0 · none passed
   0—**not one history-gate test or zero-assertion test was removed**.
4. **The history gate was the largest legitimate source of retained tests** (313 entries): it
   demonstrates that “pinning a real incident” is more reliable than “copying a phrase from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: of the 26 assertion-free tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail** under
Part Seven of coding-rules: no clause-gate hit, no history-gate hit, and no assertion anywhere in
the body). The per-entry decisions and “same-cell coverage” are provided by the 0.6-11a decision
table (21 deleted / 5 kept). This page does not repeat the rationale and records only the execution
result.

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
- **5 kept** (the decision table could not identify replacement coverage, so they were retained
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: of the 18 “weak-assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were kept** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates fail** under Part Seven of coding-rules: no clause-gate hit, no
history-gate hit, and the body contains only weak assertions such as `is_some()` / `is_none()`—it
does not pin binding power or the parse result).

The difference from the first batch must be stated clearly: these tests **contain assertions** and
are not empty tests. They are retired because “all three gates fail + zero incremental coverage,”
not because they “have no assertions”—every test selected for deletion has an identified
**replacement unit-level coverage test in the same module**.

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
  `test_prefix_info_eof`—see the commit message (Task 0.6, second test-retirement batch) for the
  per-entry rationale. The reasons fall into two categories: **the proof gate applies** (the first
  three, along with `test_prefix_info_at` / `test_prefix_info_eof`, are the only unit-level
  observation points for their corresponding facts, and no second unit test in the repository
  observes them), and **the history gate applies** (`break_removed` / `continue_removed` name #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals—this has been
fixed.**

The old implementation located function bodies by balancing braces without distinguishing real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so they skewed the balance and truncated the function body: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, and the “assertion summary”
captured the remainder of the file (`matchesx11 assertx24 …`), causing it to be bucketed as “pending
adjudication” rather than “retirement candidate”—**the wrong bucket**.

Fix: Added `mask_noncode`, which first replaces the contents of string literals / character literals
/ line comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, and line numbers and line counts remain unchanged),
then balances the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the history gate still read the original source, and the criteria themselves have not
been relaxed. `--selftest` gained four cases (paired / unpaired braces in ordinary strings, braces
in raw strings and block comments, and braces in character literals), each followed by a sentinel
test—the old implementation extracted the wrong boundary for all four, while the new implementation
gets all four right.

### Tests Affected by the Same Bug: 11

Counting method: Compare **the function-body boundaries before and after the fix** on a per-file,
per-test basis (the old implementation balanced braces including those in literals, whereas the new
implementation balances them after masking); any test with different boundaries was affected. Of
3,413 repository-wide tests, the old implementation extracted the wrong boundaries for **11**:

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

### Bucket Differences Before and After the Fix: 2

Of the other 9, **8 affected only the “assertion summary” column** (the bucket did not change), and
**1 did not even change the summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, which contained no assertion token). The 8 summary
changes are listed individually in the commit message.

| Test Name                   | File                                          | Old Bucket                                  | New Bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and body contain neither a § section number nor issue/regression/defect/incident ⇒ both the clause gate and history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                    |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” falsely classifying it under the history gate; none of those terms occurs in the real function body ⇒ the history gate no longer applies; the file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit but has not been confirmed by the sample audit ⇒ pending verification |

The distribution changed accordingly: clause 1,713 → 1,714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2,121 → 2,122 · pending adjudication 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count did not change (3,413)**—this round changed only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept.** (A single directory cluster = the `middle::passes::codegen` module under
test; criterion = all **three gates fail** under Part Seven of coding-rules.)

This batch follows the **retention rule** established by the previous batch: a unit-level
observation point may be replaced only by another **unit test**; corpus/integration tests operate
across the process boundary and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (only the function
    name differs after comments are removed): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns non-Void, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    body is pure duplication ⇒ zero incremental coverage. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “a name cannot be found after being popped”
    use the same path in `SymbolScopeManager::lookup` (each layer calls `scope.get(name)`, returning
    `None` if it is not found) ⇒ this test contributes no incremental coverage. Replacement coverage
    = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path “execute
    directly without serialization” (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for a
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate
    overflow checks that do not cover this function; no second repository-wide case drives `to_reg`
    out of range). `is_err()` is a discriminating assertion (removing the guard would turn the test
    red), not merely a check that no panic occurred.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criterion Correction” below)

The census’s recognition of “delegated assertions,” `\b(assert|check)[A-Za-z_]*\s*\(`, **could not
recognize helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was **not recognized as an assertion**— 2 of the 5 candidates in this
batch were consequently mis-bucketed as “no assertions anywhere in the body.”

After all 15 repository-wide “none passed” entries were manually reviewed (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 actually contained
assertions**—3 used the numeric helper above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The other 11 truly contained no assertions.

**Taking these 4 directly from the machine’s “none passed” bucket would have wrongly deleted tests
with meaningful assertions**—the per-entry manual review in this batch prevented that; the
generator-side fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots have been fixed: digits in helper names, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411); it
changes only how the generator recognizes whether a test body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing such calls were
   treated as “having no assertions anywhere in the body.”
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is in an arm, so the `assert!` macro is not visible lexically (test-specification rule
   6.1 requires `assert!(matches!(...))`, but existing code contains this form). Recognition method:
   scan the expression from the `match` keyword to the first `{`, determine the block boundary by
   **balancing braces**, and only treat the block as containing an assertion if `panic!(` appears
   within it. **The determination is performed on masked lines**— braces in strings and comments do
   not participate in balancing, and `panic!` in comments is not recognized as an assertion.

### Bucket Differences: 3 (the Gate and Disposition Changed)

| Test Name                                           | File                                           | Old Bucket                         | New Bucket                                  | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | ---------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | None passed / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | None passed / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and did not match the old pattern; it is now recognized as an assertion                                                                                          |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | None passed / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization-roundtrip test)                                                                                                                                                                                                             |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition did not
change): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!` form),
and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3; `src/package/tests/cache.rs`:
1—helper names containing digits).

**The relaxation changes only the “none passed” tier**: that tier is the machine’s **confident
verdict** (no assertion anywhere in the body), and its criterion is a hard requirement; “retirement
candidate” is only a pool awaiting manual review, and the size of that pool is not a verdict.
Therefore, all other buckets, including the weak-assertion pool, retain their original criteria.
Result: gate none passed 14 → 11 · pending adjudication 923 → 926; disposition retirement candidate
103 → 100 · pending adjudication 411 → 414.

### Existing “None Passed” Entries: 11 Manual Review Conclusions

After all 11 repository-wide “none passed” entries were manually reviewed against the original
source, **all 11 truly contained no assertions** (including no `assert*` / `check*` helpers, no
`match` + `panic!` form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                   |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | --------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls that only ensure it does not crash                                    | Truly no assertions (only proves it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                 |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Truly no assertions                                 |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                 |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                 |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                 |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (only proves it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Truly no assertions                                 |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                 |

Of these, 5 (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as Keep in
the 0.6-11a decision table because **no replacement coverage could be identified**; the conclusions
of this review agree with that decision.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were read from the 88 entries newly recognized as assertions, using a fixed seed
(20261107), to confirm that they really assert:

| Spot-Check Entry                                            | File                                                 | Assertions in the Original Source                                                                                                     |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm, and `panic!("Expected AssocType")` if it does not match                                   |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, and `panic!("expected InvalidPackage, got …")` otherwise                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type, and `panic!("不是 Dynamic 变体…")` otherwise                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, and `panic!("Expected TokensDelta variant")` otherwise                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message, and `panic!("不是 Disproved…")` otherwise |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would turn them red)—**the relaxation did not go too far**. The negative controls were also
added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither
may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits + recognition
of the `match` + `panic!` form disabled), all the newly added `--selftest` cases **failed**, with
exit code 1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the whole thing.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend’s test directories), 1 was retired and 9 were
kept** (a single directory cluster, with all three files read before judgment:
`tests/bytecode_load.rs` 4 entries · `tests/weak.rs` 2 entries · `executor/tests/debug.rs` 4
entries). Criterion = the **three gates** under Part Seven of coding-rules; retention rule = “a
unit-level observation point may be replaced only by another unit test; corpus/integration tests
operate across the process boundary”; **deletion requires identifying a concrete replacement
coverage test name; if it cannot be identified or understood, the test must be kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, performs one step,
  then obtains `capture_stack`) and makes **strictly stronger** assertions: it asserts that the
  stack is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position),
  whereas the listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —truth of the former implies truth of the latter ⇒ zero incremental
  coverage.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each entry, each is the
  **only unit-level observation point** for some property (the two load branches for the magic
  number/version are distinct, as are the YXBC routing layer and the two sides of Weak for
  Some/None; likewise the no-frame step, the step_out stack pop, and running to completion with an
  empty stack), and no unit test that could replace them could be identified ⇒ retain under the hard
  requirement. See the commit message for the per-entry basis (the decision table is not included in
  this page).
- **Figures**: Repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counted 1 `-#[test]`
  line and 0 `+#[test]` lines; the dominant test `test_capture_stack_during_execution` passed
  independently. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 · clause
  1,713 · history 313 · proof 447 · none passed 11 · pending verification 2,121 · keep 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: mechanically retired 1,353 unit tests under the rule “for the same symbol and result
category, retain only the strongest entry”** (only unit tests under `src/**/tests/**` were changed;
not a single test in the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without per-entry rationale)**: For the same symbol under test and
  the same assertion-result category, retain only the entry with the strongest assertion and delete
  the rest.
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository call). Symbols are qualified by
    repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a particular error code (E code) / a particular variant
    match / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries in a group have equal strength,
    retain the first one in the file.
  - When one test asserts multiple categories (making the primary category indeterminate), **retain
    it** rather than guess.
- **Three exceptions (not one was removed)**: ① the name or comment names `issue #` / regression /
  defect / incident (history gate); ② a symbol has only one test (deleting it would leave the symbol
  without a unit-level observation point); ③ `#[should_panic]` and it is the symbol’s only
  should_panic case. History-gate tests numbered 313 and “none passed” tests numbered 11 had **zero
  retirements**.
- **Figures**: Repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counted 1,353
  `-#[test]` lines and 0 `+#[test]` lines. Census by gate (current values after the 0.6-19 repeal of
  the sample audit): clause 808 · history 313 · proof 424 · pending adjudication 499 · none
  passed 11. Census by disposition (current values): keep 737 · pending verification 1,054 · pending
  adjudication 203 · retirement candidate 61. The retirement volume in this batch by gate was:
  clause 902 · pending adjudication 428 · proof 23 (the 0.6-19 reclassification of 9 entries from
  “audit-confirmed real support” to pending verification means that the current gate/disposition
  values differ from those at the time the fifth batch was closed).
- **Cleanup accompanying deletions**: Helper functions used only by deleted tests, imports that
  became unused, and fields that became unused in structs were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions requiring a record**: The census originally classified 29 entries as
  Keep, but this batch’s rule still deleted them—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which are false matches on **domain terms** such
  as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries whose
  clause support was confirmed by the audit. This batch followed the closed list of three surface
  exceptions and did not additionally protect these two categories; to restore them, fill them back
  according to this page’s keep/delete comparison table.
- **Invalidation and repeal of the sample audit**: The 40-entry sample was drawn from the test pool
  using a fixed seed; after the fifth-batch retirement, 38 entries of the original sample no longer
  existed, so the audit’s `--check` consistently reported “38 missing, 38 extra.” The sample audit
  was repealed and deleted in 0.6-19 (the script, data file, and the generator’s dependency on it
  were all removed); see “Sample Audit Repeal” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: the mechanism rollback from the 4.9.9 narrowing round retired 28 tests deleted along
with their mechanism; another 4 prohibition criteria had never entered the repository.** This batch
did not use the three gates to decide whether the tests “should be kept.” Instead, the mechanisms
under test were **rolled back in their entirety**: the criteria written for the downstream ambiguity
mechanisms in the first six rounds of 4.9.9 (candidate-provider priority / candidate-signature
comparison / owner-compatibility inference / IR-side named-argument fallback / import-name
resolution-point E5006 prohibition) were retired along with the mechanisms—without the mechanisms,
the tests had no subject under test. These deletions are recorded under the “batch” rule in
coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds plus 1 alias-import named-argument
    criterion). The 2 retained entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent
    commit nor that version’s release table included it; after the prohibition was withdrawn, there
    was no subject under test, so this batch does not reduce the release table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, and the fixture’s
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline accounting is stated separately: **relative to direct parent commit
    `ac810e97`, 405 → 404 rows** (the intermediate state had contained the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which Gate Applied**: The 2 retained entries = **history gate** (they pin a real defect
  registered in 4.9.9: cross-unit named arguments could not obtain declaration-time parameter names,
  and `E1014 available` was empty); among the 28 retired entries, most of the downstream-mechanism
  criteria introduced in the first six rounds were originally under the history gate, but the reason
  for deletion in this batch was **not** the three gates (it was not a judgment that they lacked
  value); it was the rollback of the mechanism under test.
- **Replacement Coverage**: Cross-unit named arguments through a bare-name import = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax, so it is a
  defensive guard whose unit test merely prevents accidental deletion).
- **Figures** (after this batch was regenerated): Repository-wide `#[test]` 2,680 entries / 334
  files; the previous release table had 2,688 entries, while the current tree has 2,680 entries
  (−8); the current tree has 1 entry absent from the old table, the old table has 9 entries absent
  from the current tree, and 0 same-key rows changed in content.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the whole batch.

## Sample Audit Repeal (0.6-19)

**Rationale**: The sample audit (0.6-10) measured the “actual support rate” of clause citations,
whereas the retention rule after 0.6-18 no longer examines citations (it became “for the same symbol
and result category, retain only the strongest entry,” and the test pool fell from 3,408 to 2,055).
Of the original 40 sample entries, 38 no longer existed, so the audit’s `--check` consistently
reported “38 missing, 38 extra”—leaving it in place would only produce continuous alarms. Therefore,
it was **repealed and deleted**.

**What was deleted**: The sample-audit script under `scripts/dev/` (the script that reproducibly
drew the 40 entries using a fixed seed) and its JSON data file (the per-entry decisions and basis
for all 40 entries).

**The generator’s dependency was removed at the same time**: The generator previously read the JSON
and classified “audit-confirmed real support” as “clause gate + Keep”; that branch was
deleted—**clause citations no longer have an “audit-confirmed” tier** and uniformly fall under
“clause / pending verification.”

**Distribution changes** (not one of the repository-wide 2,055 `#[test]` entries was changed; the
TSV was regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as
genuinely supported fell back to pending verification); pending verification 1,045 → 1,054; by gate:
clause 811 → 808, pending adjudication 496 → 499 (the others are unchanged: history 313 · proof 424
· none passed 11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the whole batch.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical determination; its boundaries are stated faithfully:

- **Delegated assertions are recognized by name only** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name lacks these prefixes, it will be misclassified
  as “no assertions”—the first batch of 26 entries (21 retired / 5 kept) and the second batch of 18
  entries (11 retired / 7 kept) were manually reviewed function body by function body.
- **Function-body boundaries (fixed in 0.6-13)**: When the generator extracts a function body, it
  balances braces; braces in strings / character literals and comments skew the balance and truncate
  the body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated to the
  end of the file, causing the “assertion summary” to capture the remainder of the file and the test
  to be bucketed as “pending adjudication” rather than “retirement candidate.” It now masks non-code
  regions (strings / character literals / line comments / block comments / raw strings) before
  balancing them; see “Generator Correction” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` used `[A-Za-z_]*`, which does not include digits, so calls such
  as `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such calls were
  misclassified as “having no assertions anywhere in the body.” At the time, 4 of the
  repository-wide 15 “none passed” entries actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criterion Correction”
  below.
- **The proof gate is not adjudicated**: Every test for which “both gates fail” falls only under
  “pending adjudication” or “retirement candidate”; the generator never declares that the test
  “should be deleted.”
- **No cross-file deduplication**: Exactly duplicated tests are not identified in this table (the
  0.6-2 survey measured only 1%, which does not constitute a retirement surface).
- **Clause citations uniformly require verification**: A verifiable section number in the file
  header only means that “the test maps to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so even a clause-gate
  hit is classified only as “pending verification” and must be verified by a human before the test
  can be kept.

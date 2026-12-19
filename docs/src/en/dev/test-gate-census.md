---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Classify every test in the repository one by one using the three gates from Part Seven of
  coding-rules, and provide the retirement candidate list and retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Preparatory material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a rerunnable row-by-row determination
table. The clause gate’s sample audit (40 cases) once measured the proportion of cases that “cited a
clause but could not support the assertion” and therefore **tightened the criteria**; that audit was
abolished and deleted in 0.6-19. **This page and the generator itself only read the tests and do not
modify them**; tests are retired in batches (one commit per batch, with each batch revertible as a
whole via `git revert`), and execution results are recorded in the batch retirement sections and
commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                                         |
| ----------------------------------- | ----------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Row-by-row determination table (3,613 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable; supports `--check` and `--selftest`)                                     |

## Criteria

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
| **Total**                                                                | **3,613** (403 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                        | Meaning of a hit                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable item** appears within the first 25 lines of the file header: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are assessed together with their parent `mod.rs`                                                                                                                                                                                                              | The test corresponds to an identifiable clause             |
| Incident-history gate             | The test function body, function documentation comment, or **file header** (such as `//! 回归背景：issue #226`) identifies a real failure: `issue #N` / 回归 / 缺陷 / 事故                                                                                                                                                                                                                                                                               | The test pins down an incident that actually occurred      |
| Proof gate                        | **Cannot be determined mechanically** (“If this were replaced by another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails both preceding gates automatically falls into “Pending Judgment,” not automatically “Neither Passes”; the sole exception is a body with **no assertions at all** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “Pending Judgment” or “No Assertions” can be assigned |

Rationale for tightening: the clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2,403 cases were classified as “Keep.” The stratified 40-case sample measured
in 0.6-10 found that **half of the citations could not support the assertions** (mis-citation rate:
50%; 95% interval: 35%–65%). This measurement was the **direct reason for abandoning “Keep based on
a citation alone.”** After tightening, only the section-number form is accepted, and **having a
citation still does not mean the citation supports the assertion**—all clause citations stop at
“Pending Verification.”  
(The sample audit was abolished and deleted in 0.6-19: as the test pool shrank through retirement,
38 cases from the original sample no longer existed, and `--check` always reported “missing 38
cases, extra 38 cases.” The conclusion is retained, but the audit artifacts are no longer
maintained.)

Rationale for the file-header radius: this repository’s convention is to put “回归背景：issue #N” in
the file header rather than repeat it in each test comment. Looking only at each test’s own comments
would miss the incident history for the entire file (measured: 7 cases under the test’s own radius
and 291 under the file-header radius).

### Categories Never Judged for Retirement

The following tests are **always “Keep”** and never enter the retirement candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion
  surfaces);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and crossing a process boundary);
- Status anchors whose test names contain `unchanged`, `anchor`, `guard`, `preserv`, or `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                          |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two cases: the incident-history gate is hit, or the proof gate applies (spec-shaped directory / status-anchor name)                                                                         |
| Pending Verification | A clause is cited (with a section number, or only an entire RFC without a section number), but the citation has not been manually confirmed—it must be reviewed by a human before it can be kept |
| Retirement Candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                             |
| Pending Judgment     | Both gates fail, but strong assertions are present; the machine gives no conclusion                                                                                                              |

## Distribution (Current TSV)

> The numbers in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them by hand.

| Gate                                                            | Count     |
| --------------------------------------------------------------- | --------- |
| Clause (has a verifiable item)                                  | 1,351     |
| Incident History                                                | 672       |
| Proof (spec-shaped criterion surface / status anchor)           | 862       |
| Pending Judgment (fails both gates; proof awaits manual review) | 722       |
| Neither Passes (no assertions in the body)                      | 6         |
| **Total**                                                       | **3,613** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,534** | 737 (+797)                        |
| Pending Verification | 1,703     | 1,054 (+649)                      |
| Pending Judgment     | 301       | 203 (+98)                         |
| Retirement Candidate | 75        | 61 (+14)                          |
| **Total**            | **3,613** | 2,055 (+1,558)                    |

Keep structure: 1,534 = 862 proof gates (775 spec-shaped criterion surfaces + 87 status anchors) +
672 incident-history gates.  
File-level criterion: the **clause gate covers 159 of the 403** test files.

Current full regeneration: 3,613 rows across 403 test files; per-key records are in the TSV, and
`--check` validates that this page matches the current tree.

### Two Criterion Changes at the 0.6-19 Tightening Point

1. **Keep structure**: 737 = 424 proof gates (390 spec-shaped criterion surfaces + 34 status
   anchors) + 313 incident-history gates. Of the original 2,897 cases, the 2,121 classified as “Keep
   based on a citation alone” now fall under Pending Verification. After the sample audit was
   abolished in 0.6-19, the 9 cases previously kept because the audit had “confirmed genuine
   support” also moved to Pending Verification—clause citations no longer have an “audit-confirmed”
   tier.
2. **Incident-history gate 47 → 313**: these are not newly discovered incidents, but a **correction
   in label assignment**. Under 0.6-9, cases that hit both the clause and incident-history gates
   were recorded as clause hits. After tightening, a clause hit no longer automatically resulted in
   “Keep,” so the incident-history gate had to catch them, and their counts were folded into that
   gate. The total number kept was therefore unaffected (these tests were also classified as Keep
   under 0.6-9).

The file-level criterion at the time was: among 285 test files, **136** had a verifiable section
number in the file header (the old criterion from 0.6-9 yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. The reasons for each difference
are listed below:

| Item                            | 0.6-2 survey                   | This snapshot                                                                                                                                              | Reason for the difference                                                                                                                                                                                                                                                                                    |
| ------------------------------- | ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Repository-wide `#[test]`       | 3,443                          | 2,055                                                                                                                                                      | 2 cases were added after 0.6-2 (the E3005 and E3022 check-criterion regression tests); 21 no-assertion tests were then deleted under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third batch, 1 under the fourth batch, and 1,353 under the fifth batch; net −388 |
| Number of test files            | 296                            | 285                                                                                                                                                        | Eleven entire files retired in the fifth batch                                                                                                                                                                                                                                                               |
| Clause gate                     | 227 files (77%)                | 136 files after tightening; 808 cases                                                                                                                      | The criterion was tightened from “the token appears” to “there is a section number `§<数字>`,” nearly halving the file count; the fifth batch retired 902 cases, and another 9 moved from “Keep” to Pending Verification after the sample audit was abolished in 0.6-19                                      |
| Incident-history signals        | 442 cases / 148 files          | 313 cases within the gate; three radii: 7 under the test’s own radius / 291 under the file-header radius (38 files) / 1,218 across entire files (79 files) | The 148 files in the 0.6-2 survey were broader than the current 79-file whole-file radius and used a broader vocabulary and scope; this snapshot strictly follows the four signals in the criterion card                                                                                                     |
| Characterization strong signals | 1,176 (34%) / strong 631 (18%) | Not measured                                                                                                                                               | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gate’s authority                                                                                                                                                                                      |
| Weak assertions                 | 473 (14%)                      | See the “Assertion Summary” column in the TSV                                                                                                              | The counting units differ: 0.6-2 counted patterns that assert only `is_ok`/`is_some`, whereas this snapshot uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                   |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2,403
   cases were classified as “Clause/Keep.” The sample audit measured a mis-citation rate of 50% (95%
   interval: 35%–65%)—“having a citation” and “the citation supports the assertion” are different
   things, and the old criterion treated them as equivalent. (The sample audit was abolished and
   deleted in 0.6-19; its conclusion is retained. See “Abolition of the Sample Audit” below for the
   reason.)
2. After tightening, approximately **1,202 cases genuinely had clause support** (range: 846–1,557);
   the remainder either require Pending Verification or should have been determined through the
   incident-history/proof gates.
3. **The retirement surface was unrelated to clause mis-citations**: the 136 candidates had no
   clause support (no assertions or only weak assertions). The first batch retired 21, the second
   retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15 criterion
   correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth
   batch removed 1,353 under the mechanical rule “for the same symbol and result category, keep only
   the strongest case,” reducing the candidates to 61. The fifth-batch retirement count by gate was:
   Clause 902 · Pending Judgment 428 · Proof 23 · Incident History 0 · Neither Passes 0—**not one
   case from the incident-history gate or zero-assertion line was reduced**.
4. **The incident-history gate was the largest legitimate source of “Keep”** (313 cases): it
   demonstrates that “pinning down an actual incident” is more reliable than “copying a sentence
   from an RFC.”

## First Retirement Batch (Executed 2026-11-06)

**First batch: Of the 26 “no assertions” tests in `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail**
according to Part Seven of coding-rules: no clause gate, no incident-history gate, and no assertions
in the body). The row-by-row determinations and “same-cell coverage” are provided by the 0.6-11a
determination table (21 deleted / 5 kept). This page does not repeat the reasons and records only
the execution result.

- **21 cases retired** (2 in `normalizer.rs` + 19 in `reducer.rs`): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 cases kept** (the determination table could not identify replacement coverage, so they were
  kept as required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed 2026-11-06)

**Second batch: Of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were kept** (a single directory cluster = the Pratt prefix parsing module;
criterion = all **three gates fail** according to Part Seven of coding-rules: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—it does not pin down binding power or the parse result).

The difference from the first batch must be stated clearly: these tests **contain assertions** and
are not empty tests. The reason for retirement is “all three gates fail + zero criterion increment,”
not “no assertions.” Every case selected for deletion identifies the name of a **replacement
unit-level coverage test in the same module**.

- **11 cases retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, plus `test_grouped_expr` / `test_tuple` / `test_list_literal` /
  `test_list_empty` / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 cases kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons are given case by case in the commit message (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate holds** (the first
  three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the only **unit-level**
  inspection points for their corresponding facts, and the repository has no second unit test that
  observes them), and **the incident-history gate holds** (`break_removed` / `continue_removed` cite
  #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncates function bodies when braces appear inside literals—fixed.**

The old implementation obtained a function body by balancing braces and did not distinguish real
code from braces in string/character literals or comments. Forms such as `tokenize("{")` are common
in Rust source, so the balance was skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, and the “Assertion Summary”
captured the remainder of the file (`matchesx11 assertx24 …`), causing it to be classified as
“Pending Judgment” rather than “Retirement Candidate”—**a classification error**.

The fix adds `mask_noncode`, first replacing the contents of string literals / character literals /
line comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, so line numbers and line counts do not change), and
then balances the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the incident-history gate still read the original text, and the criterion itself has
not been relaxed.  
`--selftest` adds four cases (paired and unpaired braces in ordinary strings, braces in raw strings
and block comments, and braces in character literals), each followed by a sentinel test. The old
implementation found the wrong boundary in all four cases; the new implementation finds all four
correctly.

### Tests Affected by the Same Bug: 11 Cases

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced literals directly, whereas the new implementation
balances after masking). A test is affected if its boundaries differ. The old implementation
obtained the wrong boundaries for **11** of the repository’s 3,413 tests:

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

### Classification Differences Before and After the Fix: 2 Cases

Among the other nine cases, **eight affected only the “Assertion Summary” column** (the
classification was unchanged), while **one did not even change the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, and that line contains no assertion keyword). The eight summary changes are listed case by
case in the commit message.

| Test name                   | File                                          | Old class                           | New class                                   | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending Judgment / Pending Judgment | Pending Judgment / **Retirement Candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and body contain neither a `§` section number nor issue/regression/defect/incident signals ⇒ both the clause and incident-history gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement Candidate (a candidate is not a verdict; the proof gate still requires manual review)                                    |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident History / Keep             | Clause / **Pending Verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” causing a false incident-history classification; the real body contains no such terms ⇒ the incident-history gate no longer holds; the file header has verifiable items (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation was not confirmed by the sample audit ⇒ Pending Verification |

The distribution changes accordingly: Clause 1,713 → 1,714 · Incident History 314 → 313 · Keep 776 →
775 · Pending Verification 2,121 → 2,122 · Pending Judgment 412 → 411 · Retirement Candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3,413)**—this round changes only the
implementation of the criterion and does not modify any test.

## Third Retirement Batch (Executed 2026-11-07)

**Third batch: Of the five Retirement Candidates in `src/middle/passes/codegen/tests/`, two were
retired and three were kept after case-by-case review.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates fail** according to Part
Seven of coding-rules.)

This batch retains the **keep criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests are at
the process-boundary layer and cannot replace a unit-level observation point.

- **2 cases retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is word-for-word
    identical to that of `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its documentation comment claims to verify that “the
    `execute_module` entry path returns non-`Void`,” but the body never observes the return value
    from `execute_module` (`run_fixture` discards it with `.expect(...)`)—the stated intent was
    never implemented, and the function body is a pure duplicate ⇒ zero criterion increment.
    Replacement coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strictly
    stronger coverage: a positive lookup (`lookup("a").is_some()`), a negative lookup
    (`lookup("b").is_none()`), the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” use
    the same path in `SymbolScopeManager::lookup` (walk each layer’s `scope.get(name)` and return
    `None` if not found) ⇒ this test adds no coverage. Replacement coverage = `test_scope_nesting`.
- **3 cases kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that “does
    not go through serialization before executing directly” (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no other case in the repository
    takes `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard would
    make the test fail), not merely proof that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found by This Batch (**Fixed in 0.6-15**, See “Generator Criterion Correction” Below)

The census’s recognition of “delegated assertions,” `\b(assert|check)[A-Za-z_]*\s*\(`, could not
match helpers with digits in their names: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion. As a result, two of the five
candidates in this batch were incorrectly classified as “no assertions in the body.”

After all 15 repository-wide “Neither Passes” cases were reviewed case by case (by allowing digits
in helper names and additionally recognizing the `match` + `panic!` form), **four actually contained
assertions**: three used the numeric helpers above, and one was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it was indeed asserting). The other 11 genuinely contained no
assertions.

**Taking these four cases directly from the machine’s “Neither Passes” category would have deleted
tests with valid criteria**—the case-by-case human review in this batch prevented that; the
generator-side fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.**  
This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411); it changes only
how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing such calls were
   treated as having “no assertions in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is
   written in one of the match arms, so the `assert!` macro is not lexically visible
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but existing code uses this
   form). Recognition works by scanning from the `match` keyword to the first `{` (the expression),
   then determining the block boundary through **brace balancing**; the block counts only if it
   contains `panic!(`. **The determination is performed on masked lines**—braces in strings and
   comments do not participate in balancing, and `panic!` in a comment is not treated as an
   assertion.

### Classification Differences: 3 Cases (Both the Gate and Disposition Changed)

| Test name                                           | File                                           | Old class                             | New class                           | Basis                                                                                                                                                                                                                                                               |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither Passes / Retirement Candidate | Pending Judgment / Pending Judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine makes no judgment about its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither Passes / Retirement Candidate | Pending Judgment / Pending Judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and the old pattern could not match it; it is now recognized as an assertion                                                                                            |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither Passes / Retirement Candidate | Pending Judgment / Pending Judgment | Same as above (the serialization round-trip case)                                                                                                                                                                                                                   |

Another **77 cases changed only the “Assertion Summary” column** (the gate and disposition were
unchanged): most summaries gained `match_panicxN` because the body contains the `match` + `panic!`
form, and four gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 cases;
`src/package/tests/cache.rs`: 1 case—helper names containing digits).

**The relaxation changed only the “Neither Passes” tier**: that tier is the machine’s **confident
verdict** (no assertions whatsoever in the body), and its criterion is a hard requirement.
“Retirement Candidate” is only a pool awaiting manual review, and the size of that pool is not a
verdict. Therefore, the weak-assertion pool and all other classifications follow the original
criteria.  
Result: Gate Neither Passes 14 → 11 · Pending Judgment 923 → 926; Disposition Retirement Candidate
103 → 100 · Pending Judgment 411 → 414.

### Case-by-Case Review of the Existing 11 “Neither Passes” Cases

After all 11 repository-wide “Neither Passes” cases were read in the original source and reviewed,
**all 11 genuinely contained no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, guaranteeing only that it does not crash                             | Truly no assertions (proves only that it does not panic) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains a `context()` handle and discards it                                                    | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer`s, obtains their contexts, and discards them                       | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the LSP / REPL and discards them (within the wasm32 cfg gate)                        | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the four in reducer.rs) were kept in the 0.6-11a
determination table because **no replacement coverage could be identified**; the conclusion of this
review agrees.

### Reverse Spot Check: Was the Relaxation Too Broad?

Five cases were read from the 88 cases “newly recognized as assertions,” sampled with a fixed seed
(20261107), to confirm that they genuinely assert:

| Spot-check case                                             | File                                                 | Assertion in the original source                                                                                                               |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; `panic!("Expected AssocType")` if it does not match                                                |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing constraint types in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message; `panic!("不是 Disproved…")` if it does not match |

All five assert concrete values or concrete variants (replacing the implementation with another
correct path would make them fail)—**the relaxation was not too broad**. Reverse controls were also
added to `--selftest`: a `match` without `panic!` and a `panic!` that appears only in a comment
**must not** be recognized as an assertion.

### The Criterion Has Teeth (Developmental Proof)

After reverting the generator to the old implementation (`HELPER_RE` without digits + recognition of
the `match` + `panic!` form disabled), the newly added `--selftest` cases were **all red**, with
exit code 1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the entire state.

## Fourth Retirement Batch (Executed 2026-11-07)

**Fourth batch: Of the 10 Retirement Candidates in the directory cluster `src/backends/interpreter/`
(the interpreter backend’s test directories), one was retired and nine were kept** (a single
directory cluster; all three files were read before making the determination: 4 cases in
`tests/bytecode_load.rs` · 2 in `tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criterion = the
**three gates** from Part Seven of coding-rules; keep criterion = “a unit-level observation point
can only be replaced by another unit test; corpus and integration tests are at the process-boundary
layer”; **deletion requires identifying a specific replacement coverage test name—if one cannot be
identified or understood, the case is kept**.

- **1 case retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one step, then obtain
  `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack is
  non-empty and that `stack[0].function_name == "main"` (pinning the top-of-stack position), whereas
  the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient). The former being true implies the latter ⇒ zero criterion increment.
- **9 cases kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading the original source
  case by case, each is the **only unit-level observation point** for a particular property (the
  load magic-number and version branches differ from each other, the YXBC routing layer, the two
  sides of Weak’s Some/None result, stepping with no frames, step_out popping the stack, and the
  stack being empty after running to completion). No unit test that could replace them could be
  identified ⇒ they were kept as required. The case-by-case evidence is in the commit message (the
  determination table is not included in this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominating test `test_capture_stack_during_execution` passes
  independently. Census: Retirement Candidate 99 → 98 · Pending Judgment 925 → 924 · Clause 1,713 ·
  Incident History 313 · Proof 447 · Neither Passes 11 · Pending Verification 2,121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed 2026-11-07)

**Fifth batch: Under the mechanical rule “for the same symbol and result category, keep only the
strongest case,” 1,353 unit tests were retired in bulk** (only unit tests under `src/**/tests/**`
were changed; not a single case under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without case-by-case justification)**: for the same symbol under
  test and the same assertion result category, keep only the strongest assertion and delete the
  rest.
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository call). Symbols are qualified by
    repository path and are not merged across modules by bare name.
  - Result category = concrete value / a particular error code (E code) / a particular variant match
    / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when equally strong within a group, keep the
    one that appears first in the file.
  - If a test asserts multiple categories (making the primary category indeterminate), **keep it**;
    do not guess.
- **Three exceptions (not one case was reduced)**: ① the name or comment identifies `issue #` /
  regression / defect / incident (the incident-history gate); ② a symbol has only one test (deleting
  it would leave the symbol without a unit-level observation point); ③ a `#[should_panic]` test is
  the symbol’s only should_panic case. Zero of the 313 incident-history-gate cases and the 11
  “Neither Passes” cases were retired.
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts
  `-#[test]` 1,353 lines and `+#[test]` 0 lines. Census by gate (the current values after the sample
  audit was abolished in 0.6-19): Clause 808 · Incident History 313 · Proof 424 · Pending Judgment
  499 · Neither Passes 11. Census by disposition, current values: Keep 737 · Pending Verification
  1,054 · Pending Judgment 203 · Retirement Candidate 61. The batch’s retirement count by gate was:
  Clause 902 · Pending Judgment 428 · Proof 23 (in 0.6-19, nine cases previously classified as “the
  audit confirmed genuine support” were changed to Pending Verification, so the current
  gate/disposition values differ from those at the close of the fifth batch).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 cases originally classified as “Keep”
  were still deleted by this batch’s rule—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false positives caused by domain
  terms such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 cases
  whose clause support had been confirmed by the audit. This batch followed the closed list of three
  exceptions in the criterion card and did not add protection for these two categories; to restore
  them, fill them back in using the keep/delete comparison table in this page.
- **Failure and abolition of the sample audit**: the 40-case sample was drawn from the test pool
  with a fixed seed. After the fifth-batch retirement, 38 cases from the original sample no longer
  existed, so the audit’s `--check` always reported “missing 38 cases, extra 38 cases.” The sample
  audit was abolished and deleted in 0.6-19 (the script, data file, and generator dependency were
  all removed); see “Abolition of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed 2026-11-26)

**Sixth batch: Mechanism rollback in the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while another four prohibition criteria had never been committed.**  
This batch does not use the three gates to decide whether tests “should be kept.” Instead, the
mechanisms under test were **rolled back as a whole**: the criteria written in the first six rounds
of 4.9.9 for the downstream ambiguity mechanism (candidate provider priority / candidate signature
comparison / owner compatibility inference / IR-side named-argument fallback / import-name
resolution point E5006 prohibition) retired along with the mechanism. The mechanism no longer
exists, so the tests had no object under test. These deletions are registered as a “batch” under
coding-rules 7.3 and do not enter the retirement candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 cases → 2 (28 deleted: 27
    downstream-mechanism criteria from the first six rounds + 1 alias-import named-argument
    criterion). The 2 retained cases pin down the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all four E5006 prohibition criteria retired as a
    file—the file existed only in an intermediate 4.9.9 commit and was included in neither the
    parent commit nor that version’s release manifest; after the prohibition was withdrawn, there
    was no object under test, so this batch does not decrement the release manifest.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture’s
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline counts are stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 rows** (the intermediate state included this fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture `named-args-cross-unit-method`;
    the retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained cases = **incident-history gate** (they pin down the actual
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time
  parameter name, leaving `E1014 available` empty). Although most of the 28 retired cases had
  originally been incident-history-gate cases, the reason for deletion **was not** the three gates
  (it was not a judgment that they lacked value); the mechanism was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the `named-args-cross-unit-method` project fixture; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver cases + 5 integration cases) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax and is a
  defensive guard whose unit test exists solely to prevent accidental removal).
- **Figures** (after regeneration for this batch): repository-wide `#[test]` 2,680 across 334 files;
  the previous release manifest had 2,688 cases → the current tree has 2,680 (−8); 1 case exists in
  the current tree but not in the old table, 9 cases exist in the old table but not in the current
  tree, and 0 same-key rows have changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back as a whole.

## Abolition of the Sample Audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the true support rate of clause citations, but the
retention rules after 0.6-18 no longer inspect citations (they changed to “for the same symbol and
result category, keep only the strongest case,” reducing the test pool from 3,408 to 2,055). Of the
original 40 sample cases, 38 no longer existed, and the audit’s `--check` always reported “missing
38 cases, extra 38 cases”—keeping it would only produce a continuous alarm. Therefore, it was
**abolished and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-case sample with a fixed seed) and its JSON data file (the 40 case-by-case determinations and
evidence).

**The generator’s dependency was removed**: the generator previously read that JSON and classified
“the audit confirmed genuine support” as “Clause Gate + Keep.” That branch has been deleted—**clause
citations no longer have an “audit-confirmed” tier** and always fall under “Clause / Pending
Verification.”

**Distribution changes** (the repository-wide `#[test]` count of 2,055 is **unchanged**, and the TSV
has been regenerated): Keep 746 → 737 (−9: the 9 cases previously confirmed by the audit as
genuinely supported moved back to Pending Verification); Pending Verification 1,045 → 1,054; by
gate: Clause 811 → 808, Pending Judgment 496 → 499 (all others unchanged: Incident History 313 ·
Proof 424 · Neither Passes 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back as a whole.

## Rerunning and Self-Checking

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical determination. Its boundaries are stated accurately:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name lacks both prefixes, it will be misclassified as
  “No Assertions”—the first batch of 26 cases (21 retired / 5 kept) and the second batch of 18 cases
  (11 retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: the generator obtains a function body by balancing
  braces, and braces in strings / character literals or comments skew that balance, truncating the
  function body. `test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated
  to the end of the file, causing the “Assertion Summary” to capture the rest of the file and the
  test to be classified as “Pending Judgment” rather than “Retirement Candidate.” The generator now
  masks non-code regions (strings / character literals / line comments / block comments / raw
  strings) before balancing; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as having “no assertions in the body.” At the time, 4 of the repository’s 15
  “Neither Passes” cases actually contained assertions (three numeric helpers and one `match` +
  `panic!` form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: every test that fails both preceding gates falls only under
  “Pending Judgment” or “Retirement Candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: exactly duplicated tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations always require verification**: a verifiable section number in the file header
  only means that the test “corresponds to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not determine whether it does, so a clause hit
  stops at “Pending Verification” and must be reviewed by a human before the test can be kept.

---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6, “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (Clause / History / Proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable per-test decision table. A
sampling audit of the Clause gate (40 cases) measured the proportion of tests that “cited a clause
but could not support their assertions” and therefore **tightened the criteria**. That audit was
repealed and deleted in 0.6-19. **This page and the generator itself are read-only and do not modify
tests**; test retirement is performed in batches (one commit per batch, with the entire batch
revertible via `git revert`), and the results are recorded in the batch-retirement subsections below
and in the commit messages.

Artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2,847 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Criteria

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root-package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2847** (356 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Meaning of a hit                                               |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable reference** appears in the first 25 lines of the file: a section-number form such as `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); for files under `src/**/tests/`, inspect the parent `mod.rs` as well                                                                                                                                                                                                                          | The test can be mapped to an identifiable clause               |
| History gate                      | The test function body, function documentation comment, or **file header** (such as `//! Regression context: issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                              | The test pins down an incident that actually occurred          |
| Proof gate                        | **The machine cannot determine this** (“Would it turn red if replaced with a different correct implementation?” requires human judgment). Therefore, every test that fails the first two gates is classified as “Pending adjudication” rather than automatically “Neither gate”; the sole exception is a test with **no assertions in its body** (including no assertions delegated to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “Pending adjudication” or “No assertions” can be assigned |

Rationale for the tightening: the Clause gate in 0.6-9 only required the file header to **contain
the token `§`, `RFC`, or `SPEC`**, so 2,403 tests were classified as “Clause / Keep”. A 40-case
stratified sample in 0.6-10 found that **half of the references could not support their assertions**
(mis-citation rate: 50%; 95% interval: 35%–65%)—this measurement was the **direct reason for
abandoning the rule “keep based on a citation alone.”** After tightening, only section-number forms
are accepted, and **having a citation still does not mean that the citation supports the
assertion**—all Clause references are classified only as “Pending verification”. (This sampling
audit was repealed and deleted in 0.6-19: as the test pool shrank through retirement, 38 of the
original samples no longer existed, and `--check` consistently reported “missing 38, extra 38”; the
conclusion is retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository conventionally puts “Regression context: issue
#N” in the file header and does not repeat it in each test’s comment. Looking only at a test’s own
comment would miss the history of the entire file (measured: 7 cases within the test itself, 291 via
the file header).

### Categories That Are Never Classified for Retirement

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and project-shape tests under `tests/project-corpus/**`
  (criterion surfaces);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and crossing the process boundary);
- Status anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                           |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the History gate hits, or the Proof gate holds (spec-shaped directory / status-anchor name)                                                                                       |
| Pending verification | A clause is cited (with a section number, or with only a whole RFC and no section number), but the reference has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | Fails both gates and its assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the Proof gate still requires manual review                             |
| Pending adjudication | Fails both gates but contains strong assertions; the machine reaches no conclusion                                                                                                                |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display convention and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them by hand.

| Gate                                                                 | Count    |
| -------------------------------------------------------------------- | -------- |
| Clause (has a verifiable reference)                                  | 1068     |
| History                                                              | 620      |
| Proof (spec-shaped criterion surface / status anchor)                | 582      |
| Pending adjudication (fails both gates; Proof awaits human judgment) | 571      |
| Neither gate (no assertions in the body)                             | 6        |
| **Total**                                                            | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1202** | 737 (+465)                        |
| Pending verification | 1349     | 1054 (+295)                       |
| Pending adjudication | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2847** | 2055 (+792)                       |

Structure of “Keep”: 1202 = Proof gate 582 (525 spec-shaped criterion surfaces + 57 status
anchors) + History gate 620. File-level count: of 356 test files, the **Clause gate** covers
**129**.

Regeneration reconciliation (after the 4.9.11 type-representation convergence): relative to the
pre-4.9.11 repository table (2,811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
four true hkt criteria, and P3 criteria for ghost arguments, conflict sets, ignored fields, and so
on), and 0 were deleted; renamed tests are recalculated by their new names. There are 2,830 rows,
recorded by key in the TSV.

Latest full regeneration (after the 4.9.11 type-representation convergence): 2,830 rows, matching
the current tree key by key (`--check` exits with 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Structure of “Keep”**: 737 = Proof gate 424 (390 spec-shaped criterion surfaces + 34 status
   anchors) + History gate 313. Of the original 2,897 tests, the 2,121 classified as “keep based on
   a single citation” are now classified as Pending verification. After the sampling audit was
   repealed in 0.6-19, the 9 tests previously classified as “audit-confirmed genuine support” were
   also moved to Pending verification—there is no longer an “audit-confirmed” tier for clause
   references.
2. **History gate 47 → 313**: these are not new history cases, but **label relocations**. In 0.6-9,
   a test that hit both the Clause and History gates was recorded under the Clause gate. After
   tightening, a Clause hit no longer automatically resulted in “Keep,” so these tests must be
   caught by the History gate, and their counts are folded into History. The total number kept is
   therefore unaffected (those tests were also classified as “Keep” in 0.6-9).

File-level count at that time: of 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the first comparison baseline. The reasons for each difference are
listed below:

| Item                           | 0.6-2 survey                  | This census                                                                                                | Reason for the difference                                                                                                                                                                                                                                                        |
| ------------------------------ | ----------------------------- | ---------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3443                          | 2055                                                                                                       | Two tests were added after 0.6-2 (check-criterion regression tests for E3005 and E3022); 21 no-assertion tests were deleted in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1,353 in the fifth batch; net −388 |
| Number of test files           | 296                           | 285                                                                                                        | Eleven entire files retired in the fifth batch                                                                                                                                                                                                                                   |
| Clause gate                    | 227 files (77%)               | 136 files after tightening; 808 by test                                                                    | The criterion was tightened from “token appears” to “has a section number `§<number>`,” nearly halving the file count; the fifth batch retired 902 tests, and the repeal of the sampling audit moved another 9 from “Keep” to Pending verification                               |
| History signal                 | 442 tests / 148 files         | 313 within the gate; three radii: test itself 7 / file header 291 (38 files) / whole file 1,218 (79 files) | The 148 files in the 0.6-2 survey represent a broader scope than this survey’s whole-file radius of 79 files, with a larger vocabulary; this census strictly uses the four card-level signals                                                                                    |
| Characterization strong signal | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                 | Characterization is not one of the three gates; incorporating it into a retirement conclusion would exceed the gate’s authority                                                                                                                                                  |
| Weak assertions                | 473 (14%)                     | See the “Assertion Summary” column in the TSV                                                              | The counting unit differs: 0.6-2 counted patterns that assert only `is_ok`/`is_some`; this census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                 |

## 0.6-19 Conclusion Summary (Historical)

1. **The Clause gate had previously been significantly inflated**: under the old criterion, 2,403
   tests were classified as “Clause / Keep”; the sampling audit measured a mis-citation rate of 50%
   (95% interval: 35%–65%)—“citation” and “citation supports the assertion” are different things,
   and the old criteria conflated them. (This sampling audit was repealed and deleted in 0.6-19; its
   conclusion is retained; see “Sampling Audit Repeal” below for the reason for deletion.)
2. **After tightening, approximately 1,202 tests genuinely have clause support** (range: 846–1,557);
   the rest must either await verification or be adjudicated through the History/Proof gates.
3. **The retirement surface is unrelated to clause mis-citations**: the 136 candidates have no
   clause references (no assertions/weak assertions); the first batch retired 21, the second retired
   11, the generator correction added 1, the third batch removed 2, the 0.6-15 criteria correction
   removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed
   1,353 (using the mechanical rule “retain only the strongest test for the same symbol and result
   category”), leaving 61 candidates. The fifth batch’s retirement count by gate was: Clause 902 ·
   Pending adjudication 428 · Proof 23 · History 0 · Neither gate 0—**not a single History-gate test
   or zero-assertion test was removed**.
4. **The History gate is the largest legitimate source of “Keep”** (313 tests): it demonstrates that
   “pinning down a real incident” is more reliable than “copying a sentence from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: of 26 “no assertion” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates** in Part Seven
of coding-rules fail: no Clause gate, no History gate, and no assertions in the body). The per-test
decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21 deleted / 5 kept);
this page does not repeat the rationale and records only the execution result.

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
  commit); `git revert <sha>` rolls back the entire batch.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: of 18 “weak assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 were kept** (a single directory cluster = the Pratt prefix parser module;
criterion = all **three gates** in Part Seven of coding-rules fail: no Clause gate, no History gate,
and the body contains only weak assertions such as `is_some()` / `is_none()`—it does not pin down
binding power or the parse result).

The difference from the first batch must be made explicit: these tests **do contain assertions** and
are not empty tests. The reason for retirement is “all three gates fail + zero incremental criterion
value,” not “no assertions”—every test selected for deletion identifies a **unit-level
replacement-coverage test name in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for each follows the **same** `parse_expression → parse_prefix → prefix_info` path and
  makes stronger assertions (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the per-test rationale (Task 0.6, second
  test-retirement batch). There are two categories of reason for keeping them: **the Proof gate
  holds** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  sole unit-level traversal points for their corresponding facts, and no second unit test observes
  them), and **the History gate holds** (`break_removed` / `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Generator Correction (0.6-13)

**`body_span` truncates function bodies when it encounters braces inside literals — fixed.**

The old implementation obtained function bodies by balancing braces and did not distinguish real
code from braces in string/character literals or comments. Forms such as `tokenize("{")` are common
in Rust source, so this skewed the balance and truncated the function body: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “Assertion Summary”
to capture the remainder of the file (`matchesx11 assertx24 …`) and the test to be binned as
“Pending adjudication” rather than “Retirement candidate”—**incorrect binning**.

Fix: add `mask_noncode` to replace the contents of string literals, character literals, line
comments, block comments (which may nest), and raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`)
with spaces (preserving newlines exactly, so line numbers and line counts do not change), then
balance the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the History gate still read the original text, and the criteria themselves have not
been relaxed. `--selftest` gained four cases (paired and unpaired braces in ordinary strings, braces
in raw strings and block comments, and braces in character literals), each followed by a sentinel
test—the old implementation extracted the wrong boundary in all four cases, while the new
implementation gets all four right.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (old implementation: balance braces directly; new implementation: balance after
masking). Any test whose boundaries differ is affected. Of the 3,413 tests in the repository, the
old implementation extracted the wrong boundary for **11**:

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

### Bin Differences Before and After the Fix: 2

For the other 9 tests, **8 affected only the “Assertion Summary” column** (with no change in bin),
while **1 did not change even its summary** (`test_fstring_close_brace_escape_preserved_raw`: the
old implementation omitted the closing `}` line, which contained no assertion token). The eight
summary changes are listed individually in the commit message.

| Test name                   | File                                          | Old bin                                     | New bin                                         | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the function body contains a § section number or issue/regression/defect/incident ⇒ both the Clause and History gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement candidate (a candidate is not a verdict; the Proof gate still requires manual review)                                                            |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file, causing the absorbed text containing “regression / defect / incident” to trigger a false History-gate hit; the real function body contains none of these terms ⇒ the History gate no longer holds; the file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the Clause gate hits, but the reference has not been confirmed by the sampling audit ⇒ Pending verification |

The distribution changes accordingly: Clause 1713 → 1714 · History 314 → 313 · Keep 776 → 775 ·
Pending verification 2121 → 2122 · Pending adjudication 412 → 411 · Retirement candidate 104 → 105.
**The repository-wide `#[test]` count does not change (3413)**—this round changes only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: of 5 Retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 were kept.** (a single directory cluster = the `middle::passes::codegen` module under test;
criterion = all **three gates** in Part Seven of coding-rules fail.)

This batch retains the **criterion-to-keep policy** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests belong to
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **verbatim
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its documentation comment claims to verify that the
    `execute_module` entry path returns non-Void, but the body never observes the return value of
    `execute_module` (`run_fixture` discards it via `.expect(...)`)— the claimed intent is not
    implemented, and the body is pure duplication ⇒ zero incremental criterion value. Replacement
    coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` is identical in form to the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walk the layers via
    `scope.get(name)`, returning `None` when not found) ⇒ this test contributes zero incremental
    value. Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that
    “executes directly without serialization” (the serialization variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent
    overflow checks and does not cover this function; no second test in the repository pushes
    `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard would make
    the test red), not merely a proof that no panic occurred.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

### One Census Blind Spot Exposed by This Batch (**Fixed in 0.6-15**, see “Generator Criteria Correction” below)

The census’s “delegated assertion” recognizer, `\b(assert|check)[A-Za-z_]*\s*\(`, **cannot match
helper names containing digits**: `[A-Za-z_]*` excludes digits, so a call such as
`assert_slot_is_42(&interp)` is not recognized as an assertion— and 2 of the 5 candidates in this
batch were consequently mis-binned as “no assertions in the body.”

After all 15 repository-wide “Neither gate” cases were reviewed individually (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 actually contained
assertions**—3 used the numeric helpers described above (`assert_slot_is_42`), and 1 was
`test_weak_from_arc` in `src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it does assert). The remaining 11
genuinely contained no assertions at all.

**Directly removing these 4 based on the machine’s “Neither gate” result would have deleted tests
with criteria**—this batch avoided that only through individual human review; the generator-side fix
is described in “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: digits in helper names, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411) and
changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing one was treated
   as “having no assertions in its body.”
2. **Added support for the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion
   is written in an arm, so `assert!` is not visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: scan the
   expression from the `match` keyword to the first `{`, open the block there, determine the block
   boundary by **balancing braces**, and require a `panic!(` within the block. **The decision is
   made on masked lines**— braces in strings and comments do not participate in balancing, and
   `panic!` in comments is not treated as an assertion.

### Bin Differences: 3 (the gates and dispositions changed)

| Test name                                           | File                                           | Old bin                             | New bin                                     | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | ----------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither gate / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither gate / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and the old pattern could not match it; it is now recognized as an assertion                                                                                   |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither gate / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip test)                                                                                                                                                                                                          |

Another **77 tests changed only the “Assertion Summary” column** (with no change in gate or
disposition): most summaries gained `match_panicxN` (the body contains the `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs`, 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “Neither gate” tier**: that tier is the machine’s **confident
verdict** (the body contains no assertions whatsoever), and its criterion is a hard requirement;
“Retirement candidate” is only a pool awaiting manual review, so its size is not a verdict. All
other bins, including the weak-assertion pool, continue to use the original criteria. Result: gates
Neither gate 14 → 11 · Pending adjudication 923 → 926; dispositions Retirement candidate 103 → 100 ·
Pending adjudication 411 → 414.

### Existing “Neither Gate” Cases: 11 and Their Individual Review Conclusions

After all 11 repository-wide “Neither gate” cases were read individually, **all 11 genuinely
contained no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!` form,
and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                   | Review conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, guaranteeing only that it does not crash                           | Genuinely no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them            | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                           | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                     | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                            | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                      | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                              | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                        | Genuinely no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (within the wasm32 cfg gate)                          | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the four in reducer.rs) were classified as “Keep” by
the 0.6-11a decision table because it **could not identify replacement coverage**; the conclusions
of this review agree with that table.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five of the 88 entries newly recognized as assertions were selected with a fixed seed (20261107),
and their source was read to confirm that they really assert:

| Spot-check entry                                            | File                                                 | Assertions in the source                                                                                                                       |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching `match` arm; `panic!("Expected AssocType")` in the unmatched arm                                        |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` in the unmatched arm                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing constraint types in the matching arm; `panic!("不是 Dynamic 变体…")` in the unmatched arm                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` in the unmatched arm                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message; `panic!("不是 Disproved…")` in the unmatched arm |

All five assert concrete values or concrete variants (replacing the implementation with another
correct path would make them red)—**the relaxation did not go too far**. The reverse controls were
also added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment;
neither may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

Reverting the generator to the old implementation (`HELPER_RE` without digits + `match` + `panic!`
recognition disabled) makes every newly added `--selftest` case **fail**, with exit code 1; the new
implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the entire state.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of 10 Retirement candidates in the directory cluster `src/backends/interpreter/`
(the interpreter backend’s test directory), 1 was retired and 9 were kept** (a single directory
cluster, with all three files read before adjudication: 4 in `tests/bytecode_load.rs` · 2 in
`tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criterion = the **three gates** in Part Seven of
coding-rules; criterion-to-keep policy = “a unit-level observation point can only be replaced by
another unit test; corpus/integration tests belong to the process-boundary layer”; **a decision to
delete must identify a specific replacement-coverage test name; if none can be identified or the
test cannot be understood, it is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, performs one step,
  then obtains `capture_stack`), and its assertions are **strictly stronger**: it asserts that the
  stack is nonempty and that `stack[0].function_name == "main"` (pinning down the top-of-stack
  position), whereas the listed test asserts only `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  incremental criterion value.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source
  individually, each is the **sole unit-level observation point** for a particular property (the
  separate load branches for the magic number/version, the YXBC routing layer, both sides of Weak
  Some/None, stepping with an empty stack, step_out popping the stack, and the stack being empty
  after running to completion). No unit test capable of replacing them could be identified ⇒ kept as
  required. See the commit message for the per-test basis (the decision table is not included on
  this page).
- **Numbers**: repository-wide `#[test]` 3409 → 3408; 1 deleted = `git diff` counts 1 `-#[test]`
  line and 0 `+#[test]` lines; the dominating test `test_capture_stack_during_execution` passes on
  its own. Census: Retirement candidate 99 → 98 · Pending adjudication 925 → 924; Clause 1713 ·
  History 313 · Proof 447 · Neither gate 11 · Pending verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: mechanically retire 1,353 unit tests according to the rule “for the same symbol and
result category, retain only the strongest test”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without individual arguments)**: for the same symbol under test +
  the same assertion-result category, retain only the test with the strongest assertions, and delete
  the rest.
  - Symbol under test = a repository-internal symbol called in the test body (including one level of
    propagation through a helper in the same file); when multiple symbols are reached, classify by
    the **primary symbol** (the first repository-internal call). Symbols are qualified by repository
    path and are not merged across modules by bare name.
  - Result category = concrete value / a particular error code (E code) / a particular variant match
    / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when equally strong within a group, retain
    the first occurrence in the file.
  - If a test asserts multiple categories (making the primary category indeterminate), **retain it**
    rather than guess.
- **Three exceptions (not one test was removed under them)**: ① the name or comment names `issue #`
  / regression / defect / incident (History gate); ② a symbol has only one test (deleting it would
  leave the symbol without a unit-level observation point); ③ `#[should_panic]` is the symbol’s only
  should_panic case. **Zero of the 313 History-gate tests and 11 “Neither gate” tests were
  retired.**
- **Numbers**: repository-wide `#[test]` 3408 → 2055; 1,353 deleted = `git diff` counts 1,353
  `-#[test]` lines and 0 `+#[test]` lines. Census by gate (current values after the 0.6-19 repeal of
  the sampling audit): Clause 808 · History 313 · Proof 424 · Pending adjudication 499 · Neither
  gate 11. Census by disposition (current values): Keep 737 · Pending verification 1054 · Pending
  adjudication 203 · Retirement candidate 61. The retirement count for this batch by gate was:
  Clause 902 · Pending adjudication 428 · Proof 23 (0.6-19 reclassified 9 “audit-confirmed genuine
  support” entries as Pending verification, so the current gate/disposition values differ from those
  at the time the fifth batch was closed).
- **Cleanup alongside deletion**: helper functions used only by deleted tests, imports that became
  invalid, and structure fields that became unused were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reports 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 tests originally classified as “Keep”
  were nevertheless deleted by this batch’s rules—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were **domain-term false positives**, such
  as `test_while_guard_scope_balanced`) and 6 clause references confirmed by the audit to provide
  genuine support. This batch followed the closed three-item exception list on the criterion card
  and did not additionally protect these two categories; to restore them, fill them back according
  to the Keep/delete comparison table on this page.
- **Failure and repeal of the sampling audit**: the 40-case sample was drawn from the test pool with
  a fixed seed; after the fifth batch’s retirement, 38 of the original samples no longer existed, so
  the audit’s `--check` consistently reported “missing 38, extra 38.” The sampling audit was
  repealed and deleted in 0.6-19 (its script, data file, and the generator’s dependency on it were
  all removed); see “Sampling Audit Repeal” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: the mechanism rollback from the 4.9.9 narrowing round—28 tests deleted along with
their mechanism were retired, and 4 prohibition criteria had never entered the baseline.** This
batch does not use the three gates to decide whether tests “should be kept.” Instead, the mechanisms
under test were **rolled back wholesale**: criteria written during the first six rounds of 4.9.9 for
downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / the E5006 import-name-resolution
prohibition) were retired along with the mechanisms. The mechanism no longer exists, so the tests
have no subject. These deletions are registered under the “batch” provision of coding-rules 7.3 and
do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds
    - 1 alias-import named-argument criterion). The retained 2 pin the minimal fix for bare-name
      imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired—the
    file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor that
    version’s repository table included it; after the prohibition was withdrawn, there was no
    subject under test, so this batch does not decrement the repository table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture’s behavior
    no longer holds); the corresponding corpus-diff baseline entry was deleted in the same batch.
    The baseline accounting is stated separately: **relative to direct parent commit `ac810e97`, 405
    → 404 rows** (the intermediate state had included this fixture); **relative to pre-4.9.9
    baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate applies**: the retained 2 = **History gate** (they pin a real defect recorded in
  4.9.9: a cross-unit named argument could not obtain the declared parameter name, and
  `E1014 available` was empty); most of the 28 retired tests originally qualified for the History
  gate, but the reason for deleting them in this batch **is not the three gates** (they were not
  judged worthless); the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments using bare-name imports = the retained 2
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver tests + 5 integration tests) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax, but it is a
  defensive guard, and the unit test prevents accidental deletion).
- **Numbers** (after this batch’s regeneration): repository-wide `#[test]` 2680 in 334 files; the
  previous repository table had 2688 entries → the current tree has 2680 (−8); the current tree has
  1 entry absent from the old table, while the old table has 9 entries absent from the current tree,
  and 0 same-key rows changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the entire batch.

## Sampling Audit Repeal (0.6-19)

**Criterion**: the sampling audit (0.6-10) measured the “genuine support rate of clause references,”
but the retention rules after 0.6-18 no longer look at references (they changed to “for the same
symbol and result category, retain only the strongest test,” reducing the test pool from 3,408 to
2,055). Of the original 40 samples, 38 no longer exist, and the audit’s `--check` consistently
reports “missing 38, extra 38”—keeping it would only produce a permanent warning. It was therefore
**repealed and deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproduced the
40-case sample with a fixed seed) and its JSON data file (the 40 per-test decisions and their
bases).

**Generator dependency removed in sync**: the generator previously read that JSON and classified
“audit-confirmed genuine support” as “Clause gate + Keep”; that branch has been deleted—**clause
references no longer have an “audit-confirmed” tier** and are always classified as “Clause / Pending
verification.”

**Distribution changes** (none of the 2,055 repository-wide `#[test]` functions was changed; the TSV
was regenerated): Keep 746 → 737 (−9: the 9 previously audit-confirmed as providing genuine support
moved back to Pending verification); Pending verification 1045 → 1054; by gate: Clause 811 → 808,
Pending adjudication 496 → 499 (all others unchanged: History 313 · Proof 424 · Neither gate 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the entire batch.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-submit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical classification, and its boundaries are stated accurately:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name lacks these two prefixes, it is misclassified as
  “no assertions”—the first batch’s 26 tests (21 retired / 5 kept) and the second batch’s 18 tests
  (11 retired / 7 kept) have all had their function bodies reviewed individually.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator extracts a function body by
  balancing braces, braces in string/character literals and comments skew the balance and truncate
  the body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated to the
  end of the file, causing the “Assertion Summary” to capture the remainder of the file and the test
  to be binned as “Pending adjudication” rather than “Retirement candidate.” The generator now masks
  non-code regions first (strings / character literals / line comments / block comments / raw
  strings) and then balances the braces; see “Generator Correction” below.
- **“Delegated assertion” recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as “having no assertions in the body.” At the time, 4 of the repository’s 15
  “Neither gate” cases actually contained assertions (3 numeric helpers + 1 `match` + `panic!`
  form). The name portion is now relaxed to `[A-Za-z0-9_]*`, and recognition of the `match` +
  `panic!` form has been added; see “Generator Criteria Correction” below.
- **The Proof gate is not adjudicated**: every test that “fails both gates” is classified only as
  “Pending adjudication” or “Retirement candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: completely duplicate tests are not identified in this table
  (0.6-2 measured that they accounted for only 1%, so they do not constitute a retirement surface).
- **Clause references always require verification**: a verifiable section number in the file header
  only means that the test “can be mapped to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so even a Clause-gate
  hit reaches only “Pending verification” and must be manually verified before it can be kept.

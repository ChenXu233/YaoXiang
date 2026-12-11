---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the [three gates in Part Seven of coding-rules](./coding-rules.md)—**clause
/ medical history / proof**—and produce a rerunnable, per-item decision table. A 40-item stratified
sampling audit of the clause gate measured the proportion of tests that “cited a clause but could
not support the assertion” and thereby **tightened the criteria**; that audit was abolished and
deleted in 0.6-19. **This page and the generator itself only read tests and do not modify them**;
test retirement is executed in batches (one commit per batch, fully revertible with `git revert`),
and execution results are recorded in the retirement subsections below and in the commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-item decision table (3,321 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Criteria

### Scan Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **3,321** (388 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                              | Meaning of a hit                                                 |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause** appears in the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are evaluated together with their parent `mod.rs`                                                                                                                                                                                                             | The test maps to an identifiable clause                          |
| Medical-history gate              | The test function body, function doc comment, or **file header** (`//! Regression context: issue #226`, for example) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                         | The test pins an incident that has actually occurred             |
| Proof gate                        | **Cannot be determined mechanically** (“Would it fail with a different but correct alternative implementation?” requires human judgment). Therefore, anything that fails both preceding gates is classified as “pending adjudication” rather than automatically as “neither gate passes”; the sole exception is a test with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | The result can only be “pending adjudication” or “no assertions” |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2,403 tests were classified as “Retain.” A 40-item stratified sample measured
in 0.6-10 found that **half of the citations could not support their assertions** (mis-citation
rate: 50%; 95% interval: 35%–65%)—this measurement was the **direct reason for abandoning the rule
that a mere citation was sufficient to retain a test**. After tightening, only section-number forms
are accepted, and **the presence of a citation still does not mean that the citation supports the
assertion**—all clause references remain “pending verification.” (The sampling audit was abolished
and deleted in 0.6-19: as the test pool shrank through retirement, 38 of the original samples no
longer existed, and `--check` consistently reported “missing 38, extra 38”; the conclusion is
retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository conventionally records information such as
“Regression context: issue #N” in the file header and does not repeat it in each test's comments;
examining only the test's own comments would miss the file's medical history (measured: 7 items at
the test's own radius, 291 at the file-header radius).

### Categories Never Retired

The following tests are **always classified as “Retain”** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surfaces);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing process boundaries);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                          |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Retain               | Only two sources: a medical-history gate hit, or the proof gate (spec-shaped directory / current-state anchor name)                                                                              |
| Pending verification | Cites a clause (with a section number, or only an entire RFC without a section number), but the reference has not been manually confirmed—a human must verify it before the test can be retained |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires human review                              |
| Pending adjudication | Both gates fail, but the test has strong assertions; the machine reaches no conclusion                                                                                                           |

## Distribution (Regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criterion, L3-1 identity switch, L3-2 display semantics and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                | Count     |
| ------------------------------------------------------------------- | --------- |
| Clause (has a verifiable clause)                                    | 1,207     |
| Medical history                                                     | 653       |
| Proof (spec-shaped criterion surface / current-state anchor)        | 754       |
| Pending adjudication (both gates fail; proof awaits human judgment) | 701       |
| Neither gate passes (no assertions in the body)                     | 6         |
| **Total**                                                           | **2,830** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Retain               | **1,407** | 737 (+670)                        |
| Pending verification | 1,545     | 1,054 (+491)                      |
| Pending adjudication | 294       | 203 (+91)                         |
| Retirement candidate | 75        | 61 (+14)                          |
| **Total**            | **3,321** | 2,055 (+1,266)                    |

Composition of Retain: 1,407 = proof gate 754 (spec-shaped criterion surface 692 + current-state
anchors 62) + medical-history gate 653. File-level metric: among 388 test files, the **clause gate**
covers **149**.

Regeneration reconciliation (after the 4.9.11 type-representation closure): relative to the ingested
table before 4.9.11 (2,811), 19 entries were added (P0-a/S2/S3 representation-layer guards, four
true hkt criteria, and P3 criteria such as ghost actual arguments, conflict sets, and ignored
fields), and 0 were removed; renamed tests are recalculated under the same name. There are 2,830
rows, with each key recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation closure): 2,830 rows, matching the
current tree key by key (`--check` exits with 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Composition of Retain**: 737 = proof gate 424 (spec-shaped criterion surface 390 +
   current-state anchors 34) + medical-history gate 313. Of the original 2,897, the 2,121 tests
   “retained on the strength of a mere citation” are now pending verification (after the sampling
   audit was abolished in 0.6-19, the 9 tests previously classified as “audit-confirmed as genuinely
   supported” also moved to pending verification—clause references no longer have an
   “audit-confirmed” tier).
2. **Medical-history gate 47 → 313**: these are not newly discovered medical histories, but
   **relabeled entries**—in 0.6-9, a test that hit both the clause and medical-history gates was
   recorded under the clause gate; after tightening, a clause hit no longer automatically justified
   retention, so these entries had to be caught by the medical-history gate, and their count was
   folded into that gate. The total number retained was therefore unaffected (those tests were also
   classified as Retain in 0.6-9).

File-level metric at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Point and the 0.6-2 Survey

The figures from the 0.6-2 survey are the first comparison baseline. The reasons for each difference
are itemized below:

| Item                           | 0.6-2 Survey                   | Current                                                                                                          | Reason for the Difference                                                                                                                                                                                                                                                                                  |
| ------------------------------ | ------------------------------ | ---------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3,443                          | 2,055                                                                                                            | Two tests were added after 0.6-2 (the check-criterion regression tests for E3005 and E3022); 21 assertion-free tests were then removed under the first batch, 11 weak-assertion tests under the second batch, 2 under the third batch, 1 under the fourth batch, and 1,353 under the fifth batch; net −388 |
| Number of test files           | 296                            | 285                                                                                                              | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                                    |
| Clause gate                    | 227 files (77%)                | 136 files after tightening; 808 by item                                                                          | The criterion was tightened from “the term appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 tests, and after the sampling audit was abolished in 0.6-19, another 9 moved from “Retain” to pending verification                            |
| Medical-history signals        | 442 items / 148 files          | 313 items within the gate; three radii: test's own 7 / file header 291 (38 files) / entire file 1,218 (79 files) | The 148 files in the 0.6-2 survey were broader than the current entire-file radius of 79 files because its vocabulary and scope were larger; the current scan strictly uses the four card-surface signals                                                                                                  |
| Characterization strong signal | 1,176 (34%) / strong 631 (18%) | Not tested                                                                                                       | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gate's authority                                                                                                                                                                                    |
| Weak assertions                | 473 (14%)                      | See the TSV “Assertion Summary” column                                                                           | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; the current census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                  |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been substantially inflated**: under the old criterion, 2,403
   tests were classified as “Clause/Retain.” The sampling audit measured a 50% mis-citation rate
   (95% interval: 35%–65%)—“a citation” and “a citation that supports the assertion” are different
   things, and the old criterion treated the former as the latter. (The sampling audit was abolished
   and deleted in 0.6-19; the conclusion is retained, and the reason for deletion is described under
   “Sampling Audit Abolition” below.)
2. **After tightening, approximately 1,202 tests genuinely have clause support** (range: 846–1,557);
   the remainder must either obtain verification or were already destined for adjudication under the
   medical-history/proof gates.
3. **The retirement surface is unrelated to mis-cited clauses**: the 136 candidates had no clauses
   (no assertions/weak assertions); the first batch retired 21, the second retired 11, the generator
   correction added 1, the third batch removed 2, the 0.6-15 criterion correction removed 3, the
   redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed 1,353 under
   the mechanical rule “for the same symbol and result category, retain only the strongest test,”
   reducing the candidates to 61. The fifth batch's retirements by gate were: clause 902 · pending
   adjudication 428 · proof 23 · medical history 0 · neither gate 0—**not a single
   medical-history-gate or zero-assertion entry was removed**.
4. **The medical-history gate is the largest legitimate source of Retain** (313 entries): it
   demonstrates that “pinning a real incident” is more reliable than “copying a sentence from an
   RFC.”

## First Retirement Batch (Executed on 2026-11-06)

**Batch 1: Of the 26 assertion-free tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 retained** (a single directory cluster; criterion = **none of the three gates** in
Part Seven of coding-rules passes: no clause gate, no medical-history gate, and no assertions in the
body). The per-item decisions and “same-cell coverage” are provided by the 0.6-11a decision table
(21 deleted / 5 retained); this page does not repeat their rationale and records only the execution
result.

- **21 retired** (`normalizer.rs`: 2 + `reducer.rs`: 19): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 retained** (the decision table could not identify replacement coverage, so they were retained
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed on 2026-11-06)

**Batch 2: Of the 18 weak-assertion tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11 were
retired and 7 retained** (a single directory cluster = the Pratt prefix-parsing module; criterion =
**none of the three gates** in Part Seven of coding-rules passes: no clause gate, no medical-history
gate, and the body contains only weak assertions such as `is_some()`/`is_none()`—neither binding
power nor the parse result is pinned).

The difference from the first batch must be made explicit: these tests **do contain assertions** and
are not empty tests. The reason for retirement is “none of the three gates passes + zero criterion
increment,” not “no assertions”—every deleted test identifies a **unit-level replacement test in the
same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Each replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes a stronger
  assertion (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, plus `test_grouped_expr` / `test_tuple` / `test_list_literal` /
  `test_list_empty` / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 retained**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the per-item rationale appears in the commit message (task 0.6, second
  test-retirement batch). The retention rationale falls into two categories: **the proof gate
  holds** (the first three and `test_prefix_info_at` / `test_prefix_info_eof` are the sole
  **unit-level** observation points for their respective facts, and the repository contains no
  second unit test that observes them), and **the medical-history gate holds** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` encounters braces inside literals and truncates the function body — fixed.**

The old implementation obtained the function body by balancing braces without distinguishing actual
code from braces in string/character literals or comments. Such expressions as `tokenize("{")` are
common in Rust source, so balancing became skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, and the “Assertion Summary”
picked up the remainder of the file (`matchesx11 assertx24 …`), causing it to be bucketed as
“pending adjudication” rather than “retirement candidate”—a **misclassification**.

Fix: add `mask_noncode`, first replace the contents of string literals / character literals / line
comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`) with
spaces (preserving newlines exactly, so line numbers and line counts do not change), and then
balance the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the medical-history gate still read the original source, and the criteria themselves
have not been relaxed. `--selftest` now includes four cases (paired/unpaired braces in ordinary
strings, and braces in raw strings and block comments, plus braces in character literals), each
followed by a sentinel test—the old implementation obtained the wrong boundary in all four cases,
while the new implementation obtains all four correctly.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** for each file and
test (old implementation balancing against literals versus new implementation balancing after
masking); entries with different boundaries are affected. Of 3,413 repository-wide tests, the old
implementation obtained the wrong boundary for **11**:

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

### Before/After Bucket Differences: 2

For the other 9, **8 affected only the “Assertion Summary” column** (their buckets did not change),
while **1 did not change even its summary** (`test_fstring_close_brace_escape_preserved_raw`: the
old implementation omitted the closing `}` line, and that line contained no assertion terms). The
eight summary changes are itemized in the commit message.

| Test Name                   | File                                          | Old Bucket                                  | New Bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The actual function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and body contain neither a § section number nor issue/regression/defect/incident ⇒ both the clause and medical-history gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement candidate (a candidate is not a verdict; the proof gate still requires human review)                                                            |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Medical history / Retain                    | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” incorrectly triggering the medical-history gate; the actual function body contains no such terms ⇒ the medical-history gate no longer holds; the file header has verifiable clauses (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate hits, but the reference was not confirmed by the sampling audit ⇒ Pending verification |

The distribution changes accordingly: clause 1,713 → 1,714 · medical history 314 → 313 · Retain 776
→ 775 · pending verification 2,121 → 2,122 · pending adjudication 412 → 411 · retirement candidate
104 → 105. **The repository-wide `#[test]` count is unchanged (3,413)**—this round changed only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed on 2026-11-07)

**Batch 3: Of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 retained after per-item adjudication.** (a single directory cluster = the
`middle::passes::codegen` module under test; criterion = **none of the three gates** in Part Seven
of coding-rules passes.)

This batch retains the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests belong to
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **verbatim
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the "`execute_module` entry
    path returns non-Void,” but the body never observes `execute_module`'s return value
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was never implemented, and
    the body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the inserted `Symbol` shape
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” follow
    the same path in `SymbolScopeManager::lookup` (searching each layer through `scope.get(name)`
    and returning `None` when not found) ⇒ this test adds zero increment. Replacement coverage =
    `test_scope_nesting`.
- **3 retained**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    **not** use serialization and directly executes (the serialized variant is a different path),
    and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent
    overflow checks and does not cover this function; no second test in the repository makes
    `to_reg` overflow). `is_err()` is a discriminating assertion (removing the guard would make the
    test fail), not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criteria Correction” below)

The census's recognition of “delegated assertions” uses `\b(assert|check)[A-Za-z_]*\s*\(` and
**cannot match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call
such as `assert_slot_is_42(&interp)` is not recognized as an assertion— as a result, 2 of the 5
candidates in this batch were incorrectly bucketed as “no assertions in the body”.

After reviewing all 15 repository-wide “neither gate passes” entries line by line (after allowing
digits in helper names and additionally recognizing the `match` + `panic!` form): **4 did in fact
contain assertions**—3 used the numeric helpers above, and 1 was
`src/backends/interpreter/tests/weak.rs`'s `test_weak_from_arc` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it is indeed an assertion). The
other 11 truly contain no assertions.

**Taking these 4 directly from the machine's “neither gate passes” bucket would wrongly delete tests
that carry criteria**—the per-item human review in this batch prevented that; the generator-side fix
is described under “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411) and
changes only the generator's recognition of whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as “having no assertions in the body.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in an arm, so lexically there is no `assert!` macro (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: scan the
   expression after the `match` keyword up to the first `{`, determine the block boundary by **brace
   balancing**, and recognize it only if `panic!(` occurs within the block. **The decision is made
   on masked lines**— braces in strings and comments do not participate in balancing, and `panic!`
   in a comment is not treated as an assertion.

### Bucket Differences: 3 (Gates and Dispositions Changed)

| Test Name                                           | File                                           | Old Bucket                                 | New Bucket                                  | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------------ | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither gate passes / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but its form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither gate passes / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern could not match it; it is now recognized as an assertion                                                                                   |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither gate passes / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip test)                                                                                                                                                                                                          |

Another **77 entries changed only the “Assertion Summary” column** (their gates and dispositions
were unchanged): most summaries gained `match_panicxN` (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “neither gate passes” tier**: that tier is the machine's
**high-confidence verdict** (the body contains no assertions at all), and its criterion is a hard
requirement; “retirement candidate” is merely a pool awaiting human review, and the pool's size is
not a verdict. All other buckets, including the weak-assertion pool, follow the original criteria.
Result: neither gate passes 14 → 11 · pending adjudication 923 → 926; retirement candidate 103 → 100
· pending adjudication 411 → 414.

### Existing “Neither Gate Passes” Entries: 11 and Their Review Conclusions

After reading all 11 repository-wide “neither gate passes” entries in the original source, **all 11
truly contain no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls that merely guarantee no crash                                        | Truly no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer`s, obtains their contexts, and discards them                       | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the LSP / REPL and discards them (inside the wasm32 cfg gate)                        | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were classified as
Retain in the 0.6-11a decision table because **no replacement coverage could be identified**; the
conclusion of this review is consistent with that table.

### Reverse Sampling: Did the Relaxation Go Too Far?

Five entries were selected with a fixed seed (20261107) from the 88 newly recognized assertions and
read in the original source to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertion in the Original Source                                                                                                             |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; `panic!("Expected AssocType")` if it does not match                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` in the matching arm compares the constraint type; `panic!("不是 Dynamic 变体…")` if it does not match                        |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment;
**neither** may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator is reverted to the old implementation (`HELPER_RE` without digits + recognition
of the `match` + `panic!` form disabled), the new `--selftest` cases **all fail**, with exit code 1;
the new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores them as a whole.

## Fourth Retirement Batch (Executed on 2026-11-07)

**Batch 4: Of the 10 retirement candidates in the directory cluster `src/backends/interpreter/` (the
interpreter backend's test directories), 1 was retired and 9 retained** (a single directory cluster,
with three files read together before adjudication: `tests/bytecode_load.rs`: 4 entries ·
`tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4 entries). Criterion = the **three gates**
in Part Seven of coding-rules; retention criterion = “a unit-level observation point can only be
replaced by another unit test; corpus/integration tests belong to the process-boundary layer”;
**deletion must identify a concrete replacement coverage test by name, and if none can be identified
or the source cannot be understood, the test is retained**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one step, then obtain
  `capture_stack`), and its assertion is **strictly stronger**: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position), whereas
  the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 retained**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one in the
  original source, each is the **sole unit-level observation point** for some property (the load
  magic-number/version branches differ, the YXBC routing layer, both sides of Weak's Some/None,
  stepping with no frame, `step_out` popping the stack, and running to completion leaving the stack
  empty); no unit test that could replace them could be identified ⇒ retained under the hard
  requirement. The per-item rationale appears in the commit message (the decision table is not
  included in this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; one deletion = `git diff` counts one
  `-#[test]` line and zero `+#[test]` lines; the dominating test
  `test_capture_stack_during_execution` passes on its own. Census: retirement candidate 99 → 98 ·
  pending adjudication 925 → 924 · clause 1,713 · medical history 313 · proof 447 · neither gate
  passes 11 · pending verification 2,121 · Retain 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed on 2026-11-07)

**Batch 5: Under the mechanical rule “for the same symbol and result category, retain only the
strongest test,” 1,353 unit tests were retired in bulk** (only unit tests under `src/**/tests/**`
were changed; not a single test under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-item argument)**:
  - Tested symbol = a repository symbol called in the test body (including one level of delegation
    through a helper function in the same file); when multiple symbols are touched, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by their repository path;
    bare names are not merged across modules.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal, retain the first
    occurrence in the file.
  - When one test asserts multiple categories (making the primary category indeterminate), **retain
    it** and do not guess.
- **Three exceptions (not one was removed)**: ① the name or comments identify `issue #` / regression
  / defect / incident (medical-history gate); ② a symbol has only one test (removing it would leave
  the symbol without a unit-level observation point); ③ `#[should_panic]` is the symbol's only
  should_panic test. The 313 medical-history-gate entries and the 11 “neither gate passes” entries
  had **zero retirements**.
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts 1,353
  `-#[test]` lines and zero `+#[test]` lines. Census (by gate, current values after the sampling
  audit was abolished in 0.6-19): clause 808 · medical history 313 · proof 424 · pending
  adjudication 499 · neither gate passes 11. Census (by disposition, current values): Retain 737 ·
  pending verification 1,054 · pending adjudication 203 · retirement candidate 61. The batch's
  retirements by gate were: clause 902 · pending adjudication 428 · proof 23 (0.6-19 moved 9 entries
  “audit-confirmed as genuinely supported” to pending verification, so the current values by
  gate/disposition differ from those at the time the fifth batch closed).
- **Cleanup accompanying the deletions**: helpers used only by deleted tests, imports that became
  invalid, and obsolete struct fields were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that require a record**: 29 entries originally classified as Retain
  were nevertheless deleted by this batch's rule—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain terms**
  such as “guard” or “preserves”, e.g. `test_while_guard_scope_balanced`) and 6 entries whose clause
  support was audit-confirmed as genuine. This batch followed the closed list of the three
  card-surface exceptions and did not provide additional protection for these two categories;
  restoring them requires only filling them back from the retain/delete comparison table in this
  page.
- **Failure and abolition of the sampling audit**: the 40-item sample was drawn from the test pool
  with a fixed seed, and after the fifth batch 38 of the original samples no longer existed, so the
  audit's `--check` consistently reported “missing 38, extra 38.” The sampling audit was abolished
  and deleted in 0.6-19 (the script, data file, and generator dependency on it were all removed);
  see “Sampling Audit Abolition” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed on 2026-11-26)

**Batch 6: Mechanism rollback from the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, and 4 prohibition criteria had never entered the baseline.** This batch does
not decide whether the three gates justify retaining the tests; instead, the mechanism under test
was **rolled back as a whole**: the criteria written during the first six rounds of 4.9.9 for
downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility reasoning / IR-side named-argument fallback / imported-name resolution-point
E5006 prohibition) were retired along with the mechanism—the mechanism no longer exists, so the
tests have no object under test. These deletions are registered as a “batch” under coding-rules 7.3
and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria in the file were
    retired—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor
    that version's ingested table included it; after the prohibition was withdrawn, there was no
    object under test, so this batch does not decrement the ingested table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture's
    behavior no longer holds); the baseline entry for the same-named corpus diff was deleted in the
    same batch. Baseline accounting is stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had contained the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 basic fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate**: the 2 retained entries = **medical-history gate** (they pin a real defect
  registered in 4.9.9: cross-unit named arguments could not obtain the declaration-phase parameter
  name, leaving `E1014 available` empty); most of the 28 retired entries were originally under the
  medical-history gate, but the reason for deletion in this batch is **not** the three gates (it is
  not a judgment that they lack value); the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (driver: 10 + integration: 5) are retained
  unchanged.
- **Restoration**: `src/middle/lower/tests/query.rs`'s
  `test_method_param_info_empty_name_table_returns_none` was restored in the same batch (the
  `method_param_info` empty-name-table guard remains; this form is unreachable under the public
  syntax and is a defensive guard whose unit test exists only to prevent accidental deletion).
- **Figures** (after this batch's regeneration): repository-wide `#[test]` 2,680 entries / 334
  files; previous ingested table 2,688 entries → current tree 2,680 entries (−8); the current tree
  contains 1 entry absent from the old table, the old table contains 9 entries absent from the
  current tree, and 0 same-key rows changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back as a whole.

## Sampling Audit Abolition (0.6-19)

**Criterion**: the sampling audit (0.6-10) measured the true support rate of clause references, but
after 0.6-18 the retention rule no longer examines references (it changed to “for the same symbol
and result category, retain only the strongest test,” shrinking the test pool from 3,408 to 2,055).
Of the original 40 samples, 38 no longer exist, so the audit's `--check` consistently reports
“missing 38, extra 38”—keeping it would only produce a continuous alarm. It was therefore
**abolished and deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproduced the 40
samples with a fixed seed) and its JSON data file (per-item decisions and rationale for all 40
samples).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed as genuinely supported” as “clause gate + Retain”; that branch was
deleted—**clause references no longer have an “audit-confirmed” tier** and uniformly fall under
“Clause / Pending verification.”

**Distribution changes** (not one of the 2,055 repository-wide `#[test]` entries was changed, and
the TSV was regenerated): Retain 746 → 737 (−9: the 9 entries previously audit-confirmed as
genuinely supported moved back to pending verification); pending verification 1,045 → 1,054; by
gate: clause 811 → 808, pending adjudication 496 → 499 (the others are unchanged: medical history
313 · proof 424 · neither gate passes 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back as a whole.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two consecutive outputs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical adjudication, and its boundaries are stated honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with either prefix, it is
  misclassified as “no assertions”—the 26 tests in the first batch (21 retired / 5 retained) and the
  18 tests in the second batch (11 retired / 7 retained) have each had their function bodies
  manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when obtaining the function body, the generator
  balances braces, so braces in strings / character literals or comments skew the balance and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated to the end of the file, causing the “Assertion Summary” to pick up the remainder of
  the file and the test to be bucketed as “pending adjudication” rather than “retirement candidate.”
  It now first masks non-code regions (strings / character literals / line comments / block comments
  / raw strings) and then balances the braces; see “Generator Correction” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` are not recognized as assertions—tests containing such calls are
  misclassified as “having no assertions in the body.” At the time, 4 of the 15 repository-wide
  “neither gate passes” entries actually contained assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criteria Correction” below.
- **The proof gate is not adjudicated**: every test that fails both preceding gates is classified
  only as “pending adjudication” or “retirement candidate”; the generator never declares that a test
  “should be deleted.”
- **No cross-file deduplication**: completely duplicated tests are not identified in this table
  (0.6-2 measured this at only 1%, so it does not constitute a retirement surface).
- **Clause references are always pending verification**: a verifiable section number in the file
  header only means that the test “maps to an identifiable clause”; it does not mean that the
  reference supports the assertion. The machine does not determine whether it does, so even a clause
  hit only reaches “pending verification,” and a human must verify it before the test can be
  retained.

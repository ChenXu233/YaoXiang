---
title: 'Three-Gate Test Census'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Three-Gate Test Census

This page mechanically classifies every `#[test]` in the repository according to the **three gates
(clause / history / proof)** in [Part Seven of coding-rules](./coding-rules.md), producing an
item-by-item adjudication table that can be rerun. **Neither this page nor the generator itself
modifies tests**; test retirement is performed in batches (one commit per batch, fully revertible
with `git revert`), and execution results are recorded in the retirement subsections for each batch
and in the commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                                     |
| ----------------------------------- | ------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item adjudication table (2861 rows plus header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (can be rerun, supports `--check` and `--selftest`)                               |

## Criteria

### Scan Scope

All `#[test]`s in every `.rs` file under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2861** (357 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Meaning of a hit                                               |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable reference** appears in the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are examined together with their parent `mod.rs`                                                                                                                                                                                                              | The test maps to an identifiable clause                        |
| History gate                      | The test function body, function doc comment, or **file header** (`//! 回归背景：issue #226`, for example) identifies an actual failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                              | The test pins an incident that has actually occurred           |
| Proof gate                        | **The machine cannot adjudicate this** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails both of the first two gates is classified as “pending adjudication,” never automatically as “fails all gates”; the only exception is a body with **no assertions whatsoever** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned |

Rationale for tightening: The clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2403 tests were classified as “retain.” The stratified sample of 40 in 0.6-10
found that **half of the references did not support the assertions** (incorrect-reference rate 50%,
95% interval 35%–65%)—this measurement was the **direct reason for abandoning “retain based on a
single reference.”** After tightening, only the section-number form is accepted, and **having a
reference still does not mean that the reference supports the assertion**—all clause references
advance only to “pending verification.” (The sample audit was abolished and deleted in 0.6-19: as
the audit pool shrank with test retirement, 38 of the original samples no longer existed, and
`--check` always reported “missing 38, extra 38”; the conclusion is retained, but the audit artifact
is no longer maintained.)

Rationale for the file-header radius: This repository conventionally places information such as
“regression context: issue #N” in the file header rather than repeating it in each test comment;
looking only at the test's own comment would miss the history of an entire file (measured: 7 entries
in the test's own radius, 291 in the file-header radius).

### Categories That Are Never Judged for Retirement

The following tests are **always classified as “retain”** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (the behavioral-criteria
  surface);
- Tests under `tests/integration/**`, in `tests/formatter_integration.rs`, and in
  `tests/yx_runner*.rs` (spec-shaped and crossing a process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                     |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Retain               | Only two cases: the history gate is hit, or the proof gate applies (spec-shaped criteria surface / current-state anchor name)                                                               |
| Pending verification | A clause is cited (with a section number, or as an entire RFC without a section number), but the citation has not been manually confirmed; a human must verify it before it can be retained |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions); a candidate is not a verdict—the proof gate still requires manual review                        |
| Pending adjudication | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                       |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init-test rewrite, bare-type-item batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                               | Count    |
| ------------------------------------------------------------------ | -------- |
| Clause (with a verifiable reference)                               | 1068     |
| History                                                            | 630      |
| Proof (spec-shaped criteria surface / current-state anchors)       | 585      |
| Pending adjudication (both gates fail; proof awaits manual review) | 572      |
| Fails all gates (no assertions in the body)                        | 6        |
| **Total**                                                          | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Retain               | **1215** | 737 (+478)                        |
| Pending verification | 1301     | 1054 (+247)                       |
| Pending adjudication | 272      | 203 (+69)                         |
| Retirement candidate | 73       | 61 (+12)                          |
| **Total**            | **2861** | 2055 (+806)                       |

Retained structure: 1215 = 585 proof-gate entries (526 on the spec-shaped criteria surface + 59
current-state anchors) + 630 history-gate entries. File-level criterion: among 357 test files, the
**clause gate** covers **127**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): Relative to the
checked-in table before 4.9.11 (2811), 19 entries were added (P0-a/S2/S3 representation-layer
guards, 4 genuine hkt criteria, ghost arguments/conflict sets/field omission and other P3 criteria),
and 0 were removed; renamed tests are recalculated by name. The row count is 2830, with every key
recorded in the TSV.

The latest full regeneration (after the 4.9.11 type-representation consolidation) produced 2830
rows, key-for-key consistent with the current tree (`--check` exits 0).

### Two Criteria Changes at the Time of the 0.6-19 Tightening

1. **Retained structure**: 737 = 424 proof-gate entries (390 on the spec-shaped criteria surface +
   34 current-state anchors) + 313 history-gate entries. Of the 2121 entries in the original 2897
   that were “retained based on a single reference,” all now fall under pending verification (after
   the sample audit was abolished in 0.6-19, the 9 entries previously classified as “audit-confirmed
   as genuinely supporting” also moved to pending verification—clause references no longer have an
   “audit-confirmed” tier).
2. **History gate 47 → 313**: This does not represent newly discovered history but rather **label
   reassignment**—in 0.6-9, cases that hit both the clause and history gates were recorded under the
   clause gate. After tightening, a clause hit no longer automatically justified retention, so these
   cases had to be caught by the history gate; the total retained count is therefore unaffected
   (these tests were also classified as “retain” in 0.6-9).

File-level criterion at the time: among 285 test files, **136** had a **verifiable section number**
in the file header (the old 0.6-9 criterion identified 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. The differences and their causes
are listed item by item:

| Item                                  | 0.6-2 survey                  | Current                                                                                                                         | Reason for the difference                                                                                                                                                                                                                                                                     |
| ------------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`             | 3443                          | 2055                                                                                                                            | 2 entries were added after 0.6-2 (the E3005 and E3022 check-criteria regression tests), followed by the deletion of 21 no-assertion tests in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1353 in the fifth batch; net −388 |
| Number of test files                  | 296                           | 285                                                                                                                             | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                       |
| Clause gate                           | 227 files (77%)               | 136 files after tightening; 808 by entry                                                                                        | The criterion was tightened from “the token appears” to “there is a section number `§<number>`,” so the file count was nearly halved; the fifth batch retired 902 entries, and after the 0.6-19 sample audit was abolished, another 9 moved from “retain” to pending verification             |
| History signals                       | 442 entries / 148 files       | 313 in the gate; three radii: 7 in the test itself / 291 in the file header (38 files) / 1218 across the entire file (79 files) | The 148 files in the 0.6-2 survey were broader than the 79 files in the current whole-file radius and used a broader vocabulary and scope; the current survey strictly applies the four card-surface signals                                                                                  |
| Characterization-style strong signals | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                                      | Characterization is not one of the three gates; incorporating it into a retirement conclusion would exceed the gate's authority                                                                                                                                                               |
| Weak assertions                       | 473 (14%)                     | See the TSV “assertion summary” column                                                                                          | The counting units differ: 0.6-2 counted the pattern “asserts only is_ok/is_some”; the current survey uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                          |

## Summary of the 0.6-19 Findings (Historical)

1. **The clause gate had previously been significantly inflated**: Under the old criterion, 2403
   entries were classified as “clause/retain”; the sample measured an incorrect-reference rate of
   50% (95% interval 35%–65%)—“having a reference” and “the reference supporting the assertion” are
   different things, and the old criterion conflated them. (This sample audit was abolished and
   deleted in 0.6-19; its conclusion is retained, and the reason for deletion is described in
   “Abolition of the Sample Audit” below.)
2. **After tightening, approximately 1202 entries genuinely have clause support** (range 846–1557);
   the remainder either require pending verification or should be adjudicated under the
   history/proof gates.
3. **The retirement surface is unrelated to the clause misreference surface**: the 136 candidates
   had no clause (no assertions/weak assertions); 21 tests were already retired in the first batch
   and 11 in the second; the generator correction added 1, the third batch removed 2, the 0.6-15
   criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and
   the fifth batch removed 1353 (using the mechanical rule “for the same symbol and result category,
   retain only the strongest test”), reducing the candidate count to 61. Fifth-batch retirement by
   gate: clause 902 · pending adjudication 428 · proof 23 · history 0 · fails all gates 0—**not a
   single history-gate or zero-assertion entry was reduced**.
4. **The history gate is the largest legitimate source of retentions** (313 entries): it
   demonstrates that “pinning an actual incident” is more reliable than “copying a line from an
   RFC.”

## First Retirement Batch (Executed 2026-11-06)

**First batch: of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were retained** (a single-directory cluster; criterion = all **three gates fail**
under Part Seven of coding-rules: no clause gate, no history gate, and no assertions in the body).
The item-by-item adjudication and “same-slot coverage” are provided by the 0.6-11a adjudication
table (21 deleted / 5 retained); this page does not repeat the reasons and records only the
execution result.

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
- **5 retained** (the adjudication table could not identify replacement coverage, so the hard
  requirement is to retain them): `test_normalizer_context`,
  `test_type_computer_new_and_with_config`, `test_type_computer_compute_type_ref`,
  `test_reducer_reduce_type_ref_with_alias_chain`, `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back in full.

## Second Retirement Batch (Executed 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were retained** (a single-directory cluster = the Pratt prefix parser module;
criterion = all **three gates fail** under Part Seven of coding-rules: no clause gate, no history
gate, and the body contains only weak assertions such as `is_some()` / `is_none()`—it does not lock
down binding power or the parse result).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty. The reason for retirement is “all three gates fail + zero criterion increment,”
not “there are no assertions”—every test approved for deletion identifies a **unit-level replacement
coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (locking down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 retained**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are recorded in the commit message (task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the only unit-level
  observation points for their corresponding facts, and the repository contains no second unit test
  that observes them), and **the history gate applies** (`break_removed` / `continue_removed`
  identify #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back in full.

## Generator Fix (0.6-13)

**`body_span` truncates the function body when it encounters braces inside literals — fixed.**

The old implementation obtained the function body by balancing braces without distinguishing real
code from string/character literals or braces in comments. Forms such as `tokenize("{")` are common
in Rust source, so this skewed the balance and truncated the function body: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, and the “assertion summary”
captured the remainder of the file (`matchesx11 assertx24 …`), causing it to be classified as
“pending adjudication” rather than “retirement candidate”—**a misclassification**.

Fix: added `mask_noncode`, which first replaces the contents of string literals / character literals
/ line comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`)
with spaces (newlines are preserved as-is, and line numbers and line counts do not change), and only
then balances the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the history gate still read the original source, and the criterion itself has not
been relaxed. `--selftest` gained 4 cases (paired / unpaired braces in ordinary strings, braces in
raw strings and block comments, and braces in character literals), each followed by a sentinel
test—the old implementation obtained the wrong boundary in all 4 cases, while the new implementation
obtains the correct boundary in every case.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (the old implementation balanced literals directly, while the new implementation
balances them after masking); entries with different boundaries are affected. Of 3413 tests in the
repository, the old implementation obtained the wrong boundary for **11**:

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

Of the other 9 entries, **8 affected only the “assertion summary” column** (classification
unchanged), while **1 did not change even the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contained no assertion keyword). The 8 summary changes are recorded individually in the
commit message.

| Test name                   | File                                          | Old bucket                                  | New bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / pending adjudication | Pending adjudication / **retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; there is no § section number and no issue/regression/defect/incident reference in either the file header or function body ⇒ both the clause gate and the history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                         |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / retain                            | Clause / **pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” incorrectly triggering the history gate; the real function body contains no such wording ⇒ the history gate no longer applies; the file header contains a verifiable reference (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but it has not been confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · history 314 → 313 · retain 776 → 775 ·
pending verification 2121 → 2122 · pending adjudication 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criterion, not any test.

## Third Retirement Batch (Executed 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were retained.** (A single-directory cluster = the `middle::passes::codegen` module
under test; criterion = all **three gates fail** under Part Seven of coding-rules.)

This batch retains the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests are at the
process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **literally
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file after comments are
    removed (only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns non-Void, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the inserted `Symbol` shape
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “cannot be found after being popped” use the
    same path in `SymbolScopeManager::lookup` (walk the layers via `scope.get(name)`, returning
    `None` when not found) ⇒ this test contributes zero increment. Replacement coverage =
    `test_scope_nesting`.
- **3 retained**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that
    bypasses serialization and enters execution directly (the serialization variant is a different
    path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the `id > 255`
    rejection branch in `OperandResolver::to_reg` (the bytecode layer has separate overflow checks
    and does not cover this function; no second test in the repository causes `to_reg` to exceed the
    bound). `is_err()` is a discriminating assertion (removing the guard makes it fail), not merely
    a check that no panic occurred.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back in full.

### Census Blind Spot Found in This Batch (**fixed in 0.6-15**; see “Generator Criteria Fix” below)

The census's recognition of “delegated assertions” used `\b(assert|check)[A-Za-z_]*\s*\(`, which
could not match helper names containing digits: because `[A-Za-z_]*` does not include digits, calls
such as `assert_slot_is_42(&interp)` were **not recognized as assertions**— 2 of the 5 candidates in
this batch were consequently misclassified as “no assertions in the body.”

After reviewing all 15 repository-wide “fails all gates” entries item by item (broadening helper
names to include digits and additionally recognizing the `match` + `panic!` form): **4 actually
contain assertions**—3 use the numeric helpers above, and 1 uses the `match` + `panic!` form in
`src/backends/interpreter/tests/weak.rs` (`test_weak_from_arc`; test-specification rule 6.1 requires
`assert!(matches!(...))`, but it does assert). The other 11 genuinely contain no assertions.

**Taking these 4 directly under the machine's “fails all gates” classification would wrongly delete
tests with criteria**—manual adjudication item by item prevented that in this batch; the
generator-side fix is described in “Generator Criteria Fix (0.6-15)” below.

## Generator Criteria Fix (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411);
it changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing one was treated
   as having no assertions in its body.
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in an arm, so the `assert!` macro is not lexically visible
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but this form exists in the
   existing code). Recognition method: scan the expression from the `match` keyword to the first
   `{`, open the resulting block, determine the block boundary by **brace balancing**, and require
   `panic!(` to occur inside it. **The determination is performed on masked lines**— braces in
   strings and comments do not affect the balance, and `panic!` in a comment is not treated as an
   assertion.

### Classification Differences: 3 (the gate and disposition changed)

| Test name                                           | File                                           | Old bucket                             | New bucket                                  | Basis                                                                                                                                                                                                                                                             |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all gates / retirement candidate | Pending adjudication / pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not adjudicate its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / retirement candidate | Pending adjudication / pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains digits, which the old pattern could not match; it is now recognized as an assertion                                                                                           |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / retirement candidate | Pending adjudication / pending adjudication | Same as above (the serialization-roundtrip test)                                                                                                                                                                                                                  |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition are
unchanged): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “fails all gates” tier**: this tier is the machine's **confident
verdict** (the body contains no assertions whatsoever), and its criterion is a hard requirement; a
“retirement candidate” is only a pool awaiting manual review, so its size is not a verdict. All
other classification buckets retain their original criteria. Result: gate “fails all gates” 14 → 11
· pending adjudication 923 → 926; disposition retirement candidate 103 → 100 · pending adjudication
411 → 414.

### Item-by-Item Review of the 11 Remaining “Fails All Gates” Entries

After reviewing the original source of all 11 repository-wide “fails all gates” entries, **all 11
genuinely contain no assertions** (neither `assert*` / `check*` helpers, nor the `match` + `panic!`
form, nor `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, which guarantee only that it does not crash                          | Genuinely no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` objects, obtains their contexts, and discards them                | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (proves only that no panic occurred) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (proves only that no panic occurred) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (proves only that no panic occurred) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were retained because the
0.6-11a adjudication table **could not identify replacement coverage**; the conclusion of this
review is consistent with that table.

### Reverse Spot Check: Was the Relaxation Too Broad?

Five entries were read from the 88 entries “newly recognized as assertions,” using a fixed seed
(20261107), to confirm that they genuinely assert:

| Spot-check entry                                            | File                                                 | Assertions in the original source                                                                                                                 |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of the `match`, with `panic!("Expected AssocType")` if it does not match                               |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` if it does not match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing the constraint type in the matching arm, with `panic!("不是 Dynamic 变体…")` if it does not match                       |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` if it does not match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message, with `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation was not too broad**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment, must
**not** be recognized as an assertion.

### The Criterion Has Teeth (a Developmental Proof)

When the generator is reverted to the old implementation (`HELPER_RE` excludes digits + recognition
of the `match` + `panic!` form is disabled), all the newly added `--selftest` cases **fail**, and
the exit code is 1; the new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores them in full.

## Fourth Retirement Batch (Executed 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend's test directory), 1 was retired and 9 were
retained** (a single-directory cluster; all three files were read before adjudication:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **three gates** under Part Seven of coding-rules; retention criterion = “a
unit-level observation point can only be replaced by another unit test; corpus/integration tests are
at the process-boundary layer”; **a deletion decision must identify a specific replacement coverage
test name; if none can be identified or the test cannot be understood, retain it**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, takes one step, then
  obtains `capture_stack`) and makes **strictly stronger** assertions: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (locking down the top-of-stack position),
  whereas the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true necessarily implies the latter ⇒ zero criterion
  increment.
- **9 retained**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading the original source
  item by item, each is the **only unit observation point** for some property (the load
  magic-number/version branches differ from one another, the YXBC routing layer, the Some/None sides
  of Weak, stepping with no frame, `step_out` popping the stack, and running to completion with an
  empty stack), and no replacement unit test can be identified ⇒ retain them as required. The
  reasons for each are recorded in the commit message (the adjudication table is not included in
  this page).
- **Figures**: Repository-wide `#[test]` 3409 → 3408; the deletion decision is 1 = `git diff` counts
  `-#[test]` on 1 line and `+#[test]` on 0 lines; the dominant test
  `test_capture_stack_during_execution` passes in isolation. Census: retirement candidate 99 → 98 ·
  pending adjudication 925 → 924 · clause 1713 · history 313 · proof 447 · fails all gates 11 ·
  pending verification 2121 · retain 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back in full.

## Fifth Retirement Batch (Executed 2026-11-07)

**Fifth batch: 1353 unit tests were retired in bulk using the mechanical rule “for the same symbol
and result category, retain only the strongest test”** (only unit tests under `src/**/tests/**` were
changed; not a single entry on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without arguing each entry individually)**: For the same symbol
  under test + the same assertion result category, retain only the test with the strongest assertion
  and delete the rest.
  - The symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper in the same file); when multiple symbols are reached, classify by
    the **primary symbol** (the first repository call). Symbols are qualified by repository path and
    are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal within a group,
    retain the first occurrence in the file.
  - When a test asserts multiple categories simultaneously (making the primary category
    indeterminate), **retain it**; do not guess.
- **Three exceptions (not a single entry was reduced)**: ① the name or comment identifies `issue #`
  / regression / defect / incident (history gate); ② a symbol has only one test (deleting it would
  leave the symbol without a unit observation point); ③ `#[should_panic]` is the symbol's only
  should_panic test. **0 entries were retired from the 313 history-gate entries or the 11 “fails all
  gates” entries.**
- **Figures**: Repository-wide `#[test]` 3408 → 2055; the deletion decision is 1353 = `git diff`
  counts `-#[test]` on 1353 lines and `+#[test]` on 0 lines. Census (by gate, the current values
  after the 0.6-19 sample audit was abolished): clause 808 · history 313 · proof 424 · pending
  adjudication 499 · fails all gates 11. Census (by disposition, current values): retain 737 ·
  pending verification 1054 · pending adjudication 203 · retirement candidate 61. Fifth-batch
  retirement by gate: clause 902 · pending adjudication 428 · proof 23 (0.6-19 moved the 9 entries
  previously classified as “audit-confirmed as genuinely supporting” to pending verification, so the
  current values by gate/disposition differ from those when the fifth batch was closed).
- **Cleanup alongside deletion**: Helpers used only by deleted tests, imports that became invalid,
  and struct fields that became invalid were all cleaned up
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two deletions outside the rules that must be documented**: 29 entries originally classified as
  “retain” by the census were still deleted by this batch—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false positives caused by domain
  terms such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries
  with audit-confirmed genuine clause support. This batch followed the closed list of three
  exceptions from the card surface and provided no additional protection for these two categories;
  to restore them, follow this page's retain/delete mapping table and fill them back in.
- **Failure and abolition of the sample audit**: The 40-entry sample was drawn from the test pool
  using a fixed seed; after the fifth batch, 38 original samples no longer existed, so the audit's
  `--check` always reported “missing 38, extra 38.” The sample audit was therefore abolished and
  deleted in 0.6-19 (the scripts, data file, and the generator's dependency on them were all
  removed); see “Abolition of the Sample Audit” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back in full.

## Sixth Retirement Batch (Executed 2026-11-26)

**Sixth batch: the mechanism rollback of the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while 4 prohibition criteria never landed.** This batch does not use the
three gates to decide whether tests should be retained. Instead, the mechanism under test was
**rolled back in its entirety**: the criteria written in the first six rounds of 4.9.9 for
downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / import-name resolution point E5006
prohibition) were retired along with the mechanism—the mechanism no longer exists, so the tests have
no subject under test. These deletions are registered as a “batch” under coding-rules 7.3 and do not
enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds
    - 1 alias-import named-argument criterion). The retained 2 pin the minimal repair for bare-name
      imports.
  - `src/driver/tests/type_import_ambiguity.rs`: the 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit and was included in
    neither the parent commit nor that version's checked-in table; after the prohibition was
    withdrawn, there was no subject under test, so this batch does not reduce a row in the
    checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture's behavior
    no longer holds); the same-named corpus differential-baseline entry was deleted in the same
    batch. The baseline figures are recorded separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state contained the fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: The retained 2 = **history gate** (they pin a real defect registered in
  4.9.9: cross-unit named arguments could not obtain declaration-time parameter names, and
  `E1014 available` was empty); most of the 28 retired criteria from the first six rounds were
  originally history-gate entries, but the reason for deleting them in this batch **is not** the
  three gates (they were not judged unworthy); the mechanism under test was rolled back.
- **Replacement coverage**: Cross-unit named arguments for bare-name imports = the retained 2
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this shape is unreachable in the public syntax and is a defensive
  guard, with a unit test to prevent accidental deletion).
- **Figures** (after this batch's regeneration): Repository-wide `#[test]` 2680 across 334 files;
  the previous checked-in table had 2688 entries → the current tree has 2680 (−8); the current tree
  has 1 entry absent from the old table, the old table has 9 entries absent from the current tree,
  and 0 same-key rows required content recalculation.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back in full.

## Abolition of the Sample Audit (0.6-19)

**Criterion**: The sample audit (0.6-10) measured the “real support rate” of clause references, but
the retention rules after 0.6-18 no longer examine references (they changed to “for the same symbol
and result category, retain only the strongest test,” and the test pool fell from 3408 to 2055). Of
the original 40 samples, 38 no longer exist, and the audit's `--check` always reports “missing 38,
extra 38”—keeping it would only produce a continuous alarm. It was therefore **abolished and
deleted**.

**What was deleted**: The sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample using a fixed seed) and its JSON data file (40 item-by-item adjudications and
rationales).

**The generator's dependency was removed at the same time**: The generator previously read that JSON
and classified an entry as “clause gate + retain” when the audit had confirmed genuine support; that
branch has been deleted—**clause references no longer have an “audit-confirmed” tier** and always
fall under “clause / pending verification.”

**Distribution changes** (none of the repository-wide 2055 `#[test]` entries was changed, and the
TSV was regenerated): retain 746 → 737 (−9: the 9 entries previously classified as audit-confirmed
as genuinely supporting moved back to pending verification); pending verification 1045 → 1054; by
gate: clause 811 → 808, pending adjudication 496 → 499 (the others are unchanged: history 313 ·
proof 424 · fails all gates 11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back in full.

## Rerunning and Self-Checking

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical adjudication only, and its boundaries are stated honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks those prefixes, it is misclassified as “no
  assertions”—the 26 tests in the first batch (21 retired / 5 retained) and the 18 tests in the
  second batch (11 retired / 7 retained) all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: When the generator obtains a function body, it
  balances braces; braces in string / character literals and comments can skew the balance,
  truncating the function body—`test_prefix_info_lbrace` (which contains `tokenize("{")`) was once
  truncated to the end of the file, and the “assertion summary” captured the remainder of the file,
  causing it to be classified as “pending adjudication” rather than “retirement candidate.” The
  generator now masks non-code regions (strings / character literals / line comments / block
  comments / raw strings) before balancing the braces; see “Generator Fix” above.
- **Recognition of delegated assertions (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` uses `[A-Za-z_]*`, which does not include digits, so calls such
  as `assert_slot_is_42(&interp)` were not recognized as assertions—a test containing such a call
  was misclassified as having no assertions in its body. At the time, 4 of the repository-wide 15
  “fails all gates” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!`
  form). The name portion has now been broadened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criteria Fix” above.
- **The proof gate is not adjudicated**: Any test that fails both of the first two gates is
  classified only as “pending adjudication” or “retirement candidate”; the generator never declares
  that it “should be deleted.”
- **No cross-file deduplication**: Exactly duplicated tests are not identified in this table (0.6-2
  measured them at only 1%, which does not constitute a retirement surface).
- **All clause references are pending verification**: A verifiable section number in the file header
  only means that the test “maps to an identifiable clause”; it does not mean that the reference
  supports the assertion. The machine does not adjudicate whether it does, so even a clause-gate hit
  advances only to “pending verification”; a human must verify it before the test can be retained.

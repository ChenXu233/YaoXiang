---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6, the “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a rerunnable, item-by-item decision
table. A 40-entry sampling audit of the clause gate had measured the proportion of tests that “cited
a clause but could not support their assertions” and thereby **tightened the criteria**; that audit
was repealed and deleted in 0.6-19. **This page and the generator itself only read tests and never
modify them**; test retirement is performed in batches (one commit per batch, fully revertible with
`git revert`), and the results are recorded in the batch-retirement subsections below and in commit
messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                      |
| ----------------------------------- | -------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (3,282 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                                  |

## Criteria

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **3,282** (379 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                     | Meaning of a match                                                     |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause** appears within the first 25 lines of the file header: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); for files under `src/**/tests/`, inspect the parent `mod.rs` as well                                                                                                                                                                                                                 | The test maps to an identifiable clause                                |
| History gate                      | The test body, function documentation comment, or **file header** (such as `//! 回归背景：issue #226`) names a real failure: issue #N / regression / defect / incident                                                                                                                                                                                                                                                                                | The test pins down an incident that has actually occurred              |
| Proof gate                        | **The machine cannot determine this** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails the first two gates is classified as “pending adjudication,” never automatically as “fails all gates”; the sole exception is a body with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be classified as “pending adjudication” or “no assertions” |

Rationale for the tightening: the clause gate in 0.6-9 only required the file header to **contain
the characters `§`/`RFC`/`SPEC`**, resulting in 2,403 tests being classified as “keep.” The actual
measurement from a 40-entry stratified sample in 0.6-10 found that **half of the references could
not support their assertions** (a 50% miscitation rate, 95% interval 35%–65%). This measurement was
the **direct reason for abandoning “keep it based on a single citation.”** After the tightening,
only section-number forms are recognized, and **having a citation still does not mean that the
citation supports the assertion**—all clause citations are therefore classified only as “pending
verification.” (This sampling audit was repealed and deleted in 0.6-19: as the audit pool shrank
along with test retirement, 38 of the original samples no longer existed, and `--check` consistently
reported “38 missing, 38 extra.” The conclusion remains, but the audit artifacts are no longer
maintained.)

Rationale for the file-header radius: this repository's convention is to write “regression context:
issue #N” in the file header rather than repeat it in the comment for each test. Looking only at
each test's own comment would miss the history of an entire file (measured: 7 entries at the test's
own radius, 291 at the file-header radius).

### Categories Never Retired

The following tests are **always classified as “keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surface);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and therefore across a process boundary);
- Status-quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                   |
| -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two possibilities: the history gate matched, or the proof gate applies (spec-shaped directory / status-quo anchor name)                                                              |
| Pending verification | A clause is cited (with a section number, or only an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a human before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface consists only of weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                   |
| Pending adjudication | Both gates fail, but there are strong assertions; the machine reaches no conclusion                                                                                                       |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init-test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> verified by `--check`; do not edit them manually.

| Gate                                                                       | Count     |
| -------------------------------------------------------------------------- | --------- |
| Clause (with a verifiable clause)                                          | 1,173     |
| History                                                                    | 653       |
| Proof (spec-shaped criterion surface / status-quo anchor)                  | 749       |
| Pending adjudication (both gates fail; proof requires manual adjudication) | 701       |
| Fails all gates (no assertions in the body)                                | 6         |
| **Total**                                                                  | **2,830** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,402** | 737 (+665)                        |
| Pending verification | 1,511     | 1,054 (+457)                      |
| Pending adjudication | 294       | 203 (+91)                         |
| Retirement candidate | 75        | 61 (+14)                          |
| **Total**            | **3,282** | 2,055 (+1,227)                    |

Structure of the “keep” set: 1,402 = 749 from the proof gate (688 on the spec-shaped criterion
surface + 61 status-quo anchors) + 653 from the history gate. File-level scope: of 379 test files,
the **clause gate** covers **141**.

Regeneration reconciliation (after 4.9.11 type-representation consolidation): relative to the
inbound table before 4.9.11 (2,811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
four true HKT criteria, and P3 criteria such as phantom arguments, conflict sets, and ignored
fields), and none were removed; renames are recalculated by identical name. There are 2,830 rows,
recorded by key in the TSV.

Latest full regeneration (after 4.9.11 type-representation consolidation): 2,830 rows, matching the
current tree key by key (`--check` exits with 0).

### Two Criteria Changes at 0.6-19

1. **Structure of the “keep” set**: 737 = 424 from the proof gate (390 on the spec-shaped criterion
   surface + 34 status-quo anchors) + 313 from the history gate. Of the original 2,897 entries, the
   2,121 that were “kept based on a single citation” are now pending verification (after the
   sampling audit was repealed in 0.6-19, the 9 entries previously classified as “audit-confirmed
   genuine support” also moved to pending verification—clause citations no longer have an
   “audit-confirmed” category).
2. **History gate 47 → 313**: this was not an increase in history signals, but a **relabeling**—in
   0.6-9, cases where the clause and history gates both matched were recorded under the clause gate.
   After the tightening, a clause citation no longer automatically resulted in “keep,” so the
   history gate had to capture these cases, and their count was folded into the history total. The
   total number kept was therefore unaffected (these tests were also classified as “keep” in 0.6-9).

File-level scope at that time: of 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey figures are the first comparative baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 survey                   | This run                                                                                                                                               | Reason for the difference                                                                                                                                                                                                                                                                 |
| ------------------------------- | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3,443                          | 2,055                                                                                                                                                  | 2 tests were added after 0.6-2 (the check-criteria regression tests for E3005 and E3022), then 21 no-assertion tests were removed by the first batch, 11 weak-assertion tests by the second batch, 2 by the third batch, 1 by the fourth batch, and 1,353 by the fifth batch; net −388    |
| Number of test files            | 296                            | 285                                                                                                                                                    | 11 entire files retired in the fifth batch                                                                                                                                                                                                                                                |
| Clause gate                     | 227 files (77%)                | 136 files after tightening; 808 by item                                                                                                                | The criterion was tightened from “the characters appear” to “there is a section number `§<number>`,” so the file count was nearly halved; the fifth batch retired 902 entries, and the repeal of the sampling audit in 0.6-19 moved another 9 entries from “keep” to pending verification |
| History signals                 | 442 entries / 148 files        | 313 entries within the gate; three radii: 7 at the test's own radius / 291 at the file-header radius (38 files) / 1,218 across entire files (79 files) | The 148 files in the 0.6-2 survey covered a wider scope than this run's 79-file entire-file radius, and used a larger vocabulary and range; this run strictly follows the four signals specified for the gate                                                                             |
| Characterization strong signals | 1,176 (34%) / 631 strong (18%) | Not measured                                                                                                                                           | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gate's authority                                                                                                                                                                  |
| Weak assertions                 | 473 (14%)                      | See the “assertion summary” column in the TSV                                                                                                          | The counting units differ: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas this run uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                          |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2,403
   entries were classified as “clause/keep,” while the sampling measurement found a 50% miscitation
   rate (95% interval 35%–65%). “A citation” and “a citation that supports the assertion” are two
   different things, and the old criteria treated the former as the latter. (This sampling audit was
   repealed and deleted in 0.6-19; its conclusion remains, and the reason for deletion is described
   under “Sampling Audit Repeal” below.)
2. After tightening, approximately **1,202 entries genuinely had clause support** (range 846–1,557);
   the remainder either require pending verification or should be adjudicated through the history or
   proof gate.
3. **The retirement surface is unrelated to clause miscitation**: the 136 candidates are unrelated
   to clauses (they have no assertions or only weak assertions). The first batch already retired 21
   entries, the second retired 11, the generator correction added 1, the third batch removed 2, the
   0.6-15 criteria correction removed 3, the redundancy scan removed 1, the fourth batch removed 1,
   and the fifth batch removed 1,353 (mechanically retiring all but the strongest test for each
   symbol/result-category pair). The candidate count fell to 61. The fifth batch's retirement count
   by gate was: 902 clause · 428 pending adjudication · 23 proof · 0 history · 0 fail-all—**not a
   single entry from the history gate or the zero-assertion line was removed**.
4. **The history gate is the largest legitimate source of “keep” decisions** (313 entries): it
   demonstrates that “pinning down a real incident” is more reliable than “copying a line from an
   RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**Batch 1: of the 26 “no assertion” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail**
according to Part Seven of coding-rules: no clause gate, no history gate, and no assertions in the
body). The item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a decision
table (21 to delete / 5 to keep). This page does not repeat the reasons and records only the
execution result.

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
- **5 kept** (the decision table could not identify substitute coverage, so they were kept as
  required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls back the whole batch.

## Second Retirement Batch (Executed, 2026-11-06)

**Batch 2: of the 18 “weak assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 were kept** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates fail** according to Part Seven of coding-rules: no clause gate, no
history gate, and the body contains only weak assertions such as `is_some()` / `is_none()`, which do
not pin down binding power or the parse result).

The difference between this batch and the first must be made explicit: these tests **do contain
assertions** and are not empty tests. The reason for retirement is “all three gates fail + zero
incremental criterion,” not “there are no assertions”—every test selected for deletion identifies a
**unit-level substitute test in the same module** that provides its coverage.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Substitute coverage for
  every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes
  stronger assertions (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are recorded in the commit message (task 0.6, second
  test-retirement batch). The reasons fall into two categories: the **proof gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole unit-level
  observation points for the corresponding facts, and the repository contains no second unit test
  that observes them), and the **history gate applies** (`break_removed` / `continue_removed` name
  #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls back the whole batch.

## Generator Fix (0.6-13)

**`body_span` truncated function bodies when braces appeared inside literals—this has been fixed.**

The old implementation obtained the function body by balancing braces without distinguishing real
code from braces in strings, character literals, or comments. Forms such as `tokenize("{")` are
common in Rust source, so the balance was thrown off and the function body was truncated: the body
of `test_prefix_info_lbrace` once ran to the end of the file, and the “assertion summary” captured
the remainder of the file (`matchesx11 assertx24 …`), causing it to be classified as “pending
adjudication” rather than a “retirement candidate”—**the wrong bucket**.

Fix: add `mask_noncode`, first replace the contents of string literals, character literals, line
comments, block comments (including nested ones), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving line breaks, line numbers, and line counts), and only then
balance the braces. **The mask is used solely to locate function-body boundaries**; assertion
statistics and the history gate still read the original source, and the criteria themselves have not
been relaxed. `--selftest` now has 4 cases (paired and unpaired braces in ordinary strings, braces
in raw strings and block comments, and braces in character literals), each followed by a sentinel
test—the old implementation got all 4 boundaries wrong, while the new implementation gets all of
them right.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced raw literals, while the new implementation balances
after masking); any test whose boundaries differ is affected. Of 3,413 tests in the entire
repository, the old implementation obtained incorrect boundaries for **11**:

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

### Bucketing Differences Before and After the Fix: 2

For the other 9 entries, **8 affected only the “assertion summary” column** (the bucket did not
change), while **1 did not even change its summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, and that line contains no assertion keyword). The 8 summary changes are recorded individually
in the commit message.

| Test name                   | File                                          | Old bucket                                  | New bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; neither the file header nor the body has a § section number or an issue/regression/defect/incident ⇒ the clause and history gates both fail, and the body contains only weak assertions such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                              |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file, swallowing text containing “regression / defect / incident” and incorrectly causing the history gate to match; the real function body contains none of these terms ⇒ the history gate no longer applies; the file header has verifiable clauses (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches, but it has not been confirmed by the sampling audit ⇒ Pending verification |

The distribution changed accordingly: Clause 1,713 → 1,714 · History 314 → 313 · Keep 776 → 775 ·
Pending verification 2,121 → 2,122 · Pending adjudication 412 → 411 · Retirement candidate 104
→ 105. **The repository-wide `#[test]` count did not change (3,413)**—this round changed only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed, 2026-11-07)

**Batch 3: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 were kept after item-by-item adjudication.** (a single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates fail** according to Part
Seven of coding-rules.)

This batch follows the **keep criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests are at
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its documentation comment claims to verify that the
    `execute_module` entry path returns non-Void, but the body never observes `execute_module`'s
    return value (`run_fixture` discards it with `.expect(...)`)— the stated intent was not
    implemented, and the body is a pure duplicate ⇒ zero incremental criterion. Substitute coverage
    = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    test). Looking up a name that was never inserted and looking it up after it was popped follow
    the same path in `SymbolScopeManager::lookup` (walk the layers with `scope.get(name)`, returning
    `None` when not found) ⇒ this test adds zero coverage. Substitute coverage =
    `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    not use serialization to connect directly to execution (the serialized variant is another path),
    and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow check and does not cover this function; no second test in the entire
    repository causes `to_reg` to go out of range). `is_err()` is a discriminating assertion
    (removing the guard would make the test fail), not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls back the whole batch.

### Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criteria Correction” below)

The census's recognition of “delegated assertions,” `\b(assert|check)[A-Za-z_]*\s*\(`, **could not
match helper names containing digits**: because `[A-Za-z_]*` does not include digits, calls such as
`assert_slot_is_42(&interp)` were not recognized as assertions— so 2 of the 5 candidates in this
batch were incorrectly bucketed as “no assertions in the body.”

After reviewing all 15 repository-wide “fails all gates” entries item by item (widening helper names
to include digits and additionally recognizing the `match` + `panic!` form), **4 did in fact contain
assertions**—3 used the numeric helper above (`assert_slot_is_42`), and 1 was `test_weak_from_arc`
in `src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule
6.1 requires `assert!(matches!(...))`, but it does in fact assert). The other 11 genuinely contain
no assertions.

**If these 4 had been removed directly based on the machine's “fails all gates” classification,
tests with criteria would have been deleted by mistake**—item-by-item human adjudication in this
batch prevented that; the corresponding generator fix is described under “Generator Criteria
Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411)
and changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “having no assertions in its body.”
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in an arm, so the `assert!` macro is not visible lexically
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but existing code contains this
   form). Detection method: scan the expression from the `match` keyword to the first `{`, determine
   the block boundary by **brace balancing**, and only count the form if `panic!(` appears inside
   the block. **The decision is made on masked lines**— braces in strings and comments do not
   participate in balancing, and a `panic!` in a comment is not treated as an assertion.

### Bucketing Differences: 3

The gate and disposition both changed for 3 entries:

| Test name                                           | File                                           | Old bucket                             | New bucket                                  | Basis                                                                                                                                                                                                                                                   |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all gates / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage power |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip entry)                                                                                                                                                                                                      |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition did not
change): most gained `match_panicxN` in their summaries (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs`, 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “fails all gates” category**: that category is the machine's
**confident verdict** (there is not a single assertion in the body), and its criterion is a hard
requirement. A “retirement candidate” is only a pool awaiting manual review, so the size of that
pool is not a verdict. All other buckets, including the weak-assertion pool, continue to use the
original criteria. Result: Gate Fails all gates 14 → 11 · Pending adjudication 923 → 926;
Disposition Retirement candidate 103 → 100 · Pending adjudication 411 → 414.

### Item-by-Item Review of the Existing 11 “Fails All Gates” Entries

After reading the original source for all 11 repository-wide “fails all gates” entries, **all 11
genuinely contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and
no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, which guarantee only that it does not crash                          | Genuinely no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the lsp / repl and discards them (within the wasm32 cfg gate)                        | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Of these, 5 (`test_normalizer_context` and the 4 in reducer.rs) were classified as “keep” by the
**0.6-11a decision table because it could not identify substitute coverage**; the conclusion of this
review agrees with it.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were selected with a fixed seed (20261107) from the 88 entries newly recognized as
assertions, and their original source was read to confirm that they really assert:

| Spot-check entry                                            | File                                                 | Assertion in the original source                                                                                                               |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching `match` arm; `panic!("Expected AssocType")` if it does not match                                        |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing constraint types in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. Reverse controls were also added
to `--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment;
**neither** may be recognized as an assertion.

### The Criteria Have Teeth (a Developmental Proof)

When the generator is reverted to the old implementation (`HELPER_RE` without digits + recognition
of `match` + `panic!` disabled), all newly added `--selftest` cases **fail**, and the exit code is
1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit, and `git revert <sha>` restores the entire
state.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Batch 4: of the 10 “retirement candidates” in the `src/backends/interpreter/` directory cluster
(the interpreter backend's test directories), 1 was retired and 9 were kept** (a single directory
cluster; all three files were read together before adjudication: 4 in `tests/bytecode_load.rs` · 2
in `tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criteria = the **three gates** according to
Part Seven of coding-rules; keep criterion = “a unit-level observation point can only be replaced by
another unit test; corpus/integration tests are at the process-boundary layer”; **deletion must
identify a specific substitute-coverage test name, and if one cannot be identified or the code
cannot be understood, the test is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one step, then obtain
  `capture_stack`), and its assertions are **strictly stronger**: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning down the top-of-stack position),
  whereas the listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true necessarily implies the latter ⇒ zero incremental
  criterion.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one, they are each
  the **sole unit-level observation point** for some property (the distinct magic-number/version
  branches for loading, the YXBC routing layer, both sides of Weak's Some/None, stepping with no
  frame, step_out popping the stack, and running to completion with an empty stack), and no
  substitute unit test could be identified ⇒ they were kept as required. The basis for each is
  recorded in the commit message (the decision table is not included in this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominating test `test_capture_stack_during_execution` passes when
  run on its own. Census: Retirement candidate 99 → 98 · Pending adjudication 925 → 924 · Clause
  1,713 · History 313 · Proof 447 · Fails all gates 11 · Pending verification 2,121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls back the whole batch.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Batch 5: 1,353 unit tests were mechanically retired using the rule “for the same symbol and the
same result category, keep only the strongest test.”** (Only unit tests under `src/**/tests/**` were
changed; not a single E2E test under `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without case-by-case argument)**: for the same tested symbol and
  the same assertion-result category, keep only the test with the strongest assertion and delete the
  rest.
  - The tested symbol = a repository-internal symbol called in the test body (including one layer
    passed through a helper function in the same file); when multiple symbols are touched, classify
    by the **primary symbol** (the first repository-internal call). Symbols are qualified by their
    in-repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal within a group,
    keep the first one to appear in the file.
  - If a test asserts multiple categories (so the primary category cannot be determined), **keep
    it** and do not guess.
- **Three exceptions (not one entry was removed)**: ① the name or comment mentions `issue #` /
  regression / defect / incident (history gate); ② a symbol has only one test (removing it would
  leave the symbol with no unit-level observation point); ③ `#[should_panic]` is the symbol's only
  should_panic use case. **Zero entries were retired from the 313-entry history gate or the 11-entry
  fail-all set.**
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts
  `-#[test]` 1,353 lines and `+#[test]` 0 lines. Census by gate (current values after the 0.6-19
  repeal of the sampling audit): Clause 808 · History 313 · Proof 424 · Pending adjudication 499 ·
  Fails all gates 11. Census by disposition (current values): Keep 737 · Pending verification 1,054
  · Pending adjudication 203 · Retirement candidate 61. The retirement count in this batch by gate
  was: Clause 902 · Pending adjudication 428 · Proof 23 (0.6-19 reclassified 9 “audit-confirmed
  genuine support” entries as pending verification, so the current gate/disposition figures differ
  from those at the fifth batch's closing point).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became unused, and fields that became obsolete were all removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions requiring a record**: 29 entries that the census originally
  classified as “keep” were still deleted by this batch's rule—23 status-quo anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain
  terms** such as “guard” and “preserves,” for example `test_while_guard_scope_balanced`) and 6
  entries with audit-confirmed genuine clause support. This batch followed the closed list of
  exceptions defined by the gate card and did not add protection for these two categories; to
  restore them, backfill them using the keep/delete correspondence table in this page.
- **Failure and repeal of the sampling audit**: the 40-entry sample was drawn with a fixed seed from
  the test pool, and after the fifth batch's retirement, 38 of the original samples no longer
  existed, so the audit's `--check` consistently reported “38 missing, 38 extra.” This sampling
  audit was repealed and deleted in 0.6-19 (the script, data file, and the generator's dependency on
  it were all removed); see “Sampling Audit Repeal” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls back the whole batch.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Batch 6: mechanical rollback of the 4.9.9 narrowing round—28 tests deleted along with their
mechanism were retired, while 4 prohibition criteria had never entered the repository.** This batch
did not use the three gates to decide whether something should remain. Instead, the mechanism under
test was **rolled back wholesale**: the criteria written for the first six rounds of the downstream
ambiguity mechanism in the pre-4.9.9 tree (candidate-provider priority / candidate-signature
comparison / owner-compatibility inference / IR-side named-argument fallback / the E5006 import-name
resolution prohibition) were retired along with the mechanism—once the mechanism no longer existed,
the tests had no subject. These deletions are recorded as a “batch” under 7.3 of coding-rules and do
not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin down the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired as an
    entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit
    nor that version's inbound table included it; after the prohibition was withdrawn, there was no
    subject under test, so this batch does not decrement the inbound table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture's
    behavior no longer holds); the corresponding corpus differential-baseline entry was deleted in
    the same batch. Baseline accounting is stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had included this fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained entries = **history gate** (they pin down a real defect
  registered in 4.9.9: a cross-unit named argument could not obtain the declaration-phase parameter
  name, leaving `E1014 available` empty); many of the first six rounds of newly added mechanism
  criteria in the 28 retired entries were originally history-gate entries, but **the reason for this
  batch's deletion is not the three gates** (it is not a judgment that they were worthless); the
  tested mechanism was rolled back.
- **Substitute coverage**: cross-unit named arguments for bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no substitute
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable in the public syntax and is a defensive
  guard whose unit test only prevents accidental deletion).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2,680 entries / 334
  files; the previous inbound table had 2,688 entries → the current tree has 2,680 (−8); 1 entry
  exists in the current tree but not in the old table, 9 entries exist in the old table but not in
  the current tree, and 0 same-key rows had their content recalculated.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), and `git revert <sha>` rolls back the whole batch.

## Sampling Audit Repeal (0.6-19)

**Criterion**: the sampling audit (0.6-10) measured the true support rate of clause citations, but
after 0.6-18 the retention rule no longer examines citations (it was changed to “for the same symbol
and the same result category, keep only the strongest test,” reducing the test pool from 3,408 to
2,055). Of the original 40 samples, 38 no longer existed, so the audit's `--check` consistently
reported “38 missing, 38 extra”—keeping it would only produce a permanent alarm. It was therefore
**repealed and deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproducibly drew
the 40 samples with a fixed seed) and its JSON data file (the 40 item-by-item decisions and bases).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
deleted—**clause citations no longer have an “audit-confirmed” category** and are always classified
as “Clause / Pending verification.”

**Distribution changes** (not one of the repository-wide 2,055 `#[test]` entries was changed, and
the TSV was regenerated): Keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as
genuinely supported moved back to pending verification); Pending verification 1,045 → 1,054; by
gate: Clause 811 → 808, Pending adjudication 496 → 499 (the others unchanged: History 313 · Proof
424 · Fails all gates 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), and `git revert <sha>` rolls back the whole batch.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical decisions only and states its boundaries honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks both prefixes, it will be misclassified as
  “no assertions”—the first batch's 26 entries (21 retired / 5 kept) and the second batch's 18
  entries (11 retired / 7 kept) were all manually reviewed function body by function body.
- **Function-body boundaries (fixed in 0.6-13)**: when obtaining the function body, the generator
  balances braces, so braces in strings, character literals, and comments throw off the balance and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated to the end of the file, causing the “assertion summary” to capture the remainder of
  the file and the test to be classified as “pending adjudication” rather than a “retirement
  candidate.” It now masks non-code regions (strings / character literals / line comments / block
  comments / raw strings) before balancing the braces; see “Generator Fix” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not include digits in `[A-Za-z_]`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—a test containing such a call was
  misclassified as “having no assertions in its body.” At the time, 4 of the 15 repository-wide
  “fails all gates” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!`
  form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the `match` +
  `panic!` form has been added; see “Generator Criteria Correction” below.
- **The proof gate is not adjudicated**: any test that fails both other gates is classified only as
  “pending adjudication” or “retirement candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: completely duplicate tests are not identified in this table
  (0.6-2 measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations always require verification**: a verifiable section number in the file header
  only means that “the test maps to an identifiable clause”; it does not mean that the citation
  supports the assertion. The machine does not judge whether it does, so a clause match is
  classified only as “pending verification” and must be verified by a human before the test can be
  kept.

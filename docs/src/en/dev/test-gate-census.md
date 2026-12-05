---
title: 'Test Three-Gate Census'
description:
  'Mechanically classify every test in the repository one by one using the three gates from Part
  Seven of coding-rules, and provide a retirement candidate list together with retirement records
  for each batch'
---

# Test Three-Gate Census

This page mechanically classifies every `#[test]` in the repository according to the **three gates
(clause / history / proof)** in [Part Seven of coding-rules](./coding-rules.md), producing a
rerunnable per-test adjudication table. **This page and the generator itself only read tests and
never modify them**; test retirement is performed in batches (one commit per batch, each fully
revertible with `git revert`), and execution results are recorded in the batch-retirement
subsections below and in commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                               |
| ----------------------------------- | ------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test adjudication table (2,862 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                           |

## Criteria

### Scan Scope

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

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Meaning of a match                                            |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause reference** appears within the first 25 lines of the file header: section-number pattern `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                                  | The test can be matched to a specifically identifiable clause |
| History gate                      | The test function body, function doc comment, or **file header** (`//! Regression context: issue #226`, for example) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                        | The test pins down an incident that actually occurred         |
| Proof gate                        | **Cannot be determined by a machine** (“if replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, anything that fails both preceding gates falls into “pending adjudication” and is not automatically classified as “neither passes”; the only exception is **no assertion at all in the body** (including no assertion delegated to an `assert*`/`check*` helper, none in `match` + `panic!` form, and no `#[should_panic]`) | Can only yield “pending adjudication” or “no assertions”      |

Reason for tightening: In 0.6-9, the clause gate merely required the file header to **contain the
token `§`/`RFC`/`SPEC`**, so 2,403 entries were classified as “keep”. The stratified sample of 40
entries in 0.6-10 showed that **half of the citations could not support the assertions**
(incorrect-citation rate 50%, 95% interval 35%–65%)— this measurement was the **direct reason for
abandoning “keep based on a single citation.”** After tightening, only the section-number form is
recognized, and **having a citation still does not mean that the citation supports the
assertion**—all clause citations go only as far as “pending verification.” (The sampling audit was
abolished and deleted in 0.6-19: after the audit pool shrank because tests were retired, 38 entries
in the original sample no longer existed, so `--check` always reported “missing 38 entries, extra 38
entries”; the conclusion is retained, but the audit artifact is no longer maintained.)

Reason for the file-header radius: This repository conventionally places “Regression context: issue
#N” in the file header and does not repeat it in each test comment; looking only at a test's own
comment would miss the history of the entire file (measured: 7 entries within the test's own radius,
291 entries within the file-header radius).

### Categories Never Judged for Retirement

The following tests are **always classified as “keep”** and do not enter the retirement candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior criterion
  surfaces);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Status anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`.

### Semantics of Dispositions

| Disposition          | Meaning                                                                                                                                                                                     |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the history gate matches, or the proof gate applies (spec-shaped directory / status-anchor name)                                                                            |
| Pending verification | A clause is cited (with a section number, or merely an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a human before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires human review                         |
| Pending adjudication | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                       |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, bare type item batch, L3-1b S1, 7e batch, #593 criterion, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                   | Count    |
| ---------------------------------------------------------------------- | -------- |
| Clause (with a verifiable reference)                                   | 1055     |
| History                                                                | 631      |
| Proof (spec-shaped criterion surface / status anchors)                 | 585      |
| Pending adjudication (neither gate passes; proof pending human review) | 585      |
| Neither passes (no assertions at all in the body)                      | 6        |
| **Total**                                                              | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1216** | 737 (+479)                        |
| Pending verification | 1291     | 1054 (+237)                       |
| Pending adjudication | 282      | 203 (+79)                         |
| Retirement candidate | 73       | 61 (+12)                          |
| **Total**            | **2862** | 2055 (+807)                       |

Structure of the keeps: 1216 = proof gate 585 (spec-shaped criterion surface 526 + status
anchors 59) + history gate 631. File-level metric: among 357 test files, the **clause gate covers
124**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): Compared with the
checked-in table before 4.9.11 (2811), 19 entries were added (P0-a/S2/S3 representation-layer
guards, four genuine hkt criteria, phantom arguments/conflict sets/ignored fields and other P3
criteria), and 0 were deleted; renamed entries were recalculated under the same names. There are
2,830 rows, recorded key by key in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2,830 rows, matching
the current tree key by key (`--check` exits 0).

### Two Changes in Criteria at the 0.6-19 Tightening Point

1. **Structure of the keeps**: 737 = proof gate 424 (spec-shaped criterion surface 390 + status
   anchors 34) + history gate 313. The 2,121 entries among the original 2,897 that were “kept based
   on a single citation” now fall into pending verification (after the 0.6-19 sampling audit was
   abolished, the 9 entries previously classified as “audit-confirmed genuine support” also moved to
   pending verification—clause citations no longer have an “audit-confirmed” tier).
2. **History gate 47 → 313**: These are not new history entries, but **label realignment**—in 0.6-9,
   entries that matched both the clause and history gates were recorded as clause matches; after
   tightening, a clause match no longer automatically means “keep,” so these entries had to be
   caught by the history gate, and their counts were folded into that gate. The total number of
   keeps is therefore unchanged (these tests were also classified as “keep” in 0.6-9).

File-level criteria at the time: among 285 test files, **136** had a verifiable section number in
the file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the first-version comparison baseline. The reasons for each difference
are itemized below:

| Item                           | 0.6-2 survey                  | This snapshot                                                                                                  | Reason for the difference                                                                                                                                                                                                                                                                       |
| ------------------------------ | ----------------------------- | -------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3443                          | 2055                                                                                                           | 2 entries were added after 0.6-2 (the E3005 and E3022 check-criterion regression tests), followed by the deletion of 21 no-assertion tests in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1,353 in the fifth batch; net −388 |
| Number of test files           | 296                           | 285                                                                                                            | 11 entire files retired in the fifth batch                                                                                                                                                                                                                                                      |
| Clause gate                    | 227 files (77%)               | 136 files after tightening; 808 entries by count                                                               | The criterion was tightened from “the token appears” to “there is a section number `§<数字>`,” so the file count was nearly halved; the fifth batch retired 902 entries, and after the 0.6-19 sampling audit was abolished, another 9 moved from “keep” to pending verification                 |
| History signal                 | 442 entries / 148 files       | 313 entries in the gate; three radii: test itself 7 / file header 291 (38 files) / entire file 1218 (79 files) | The 148 files in 0.6-2 were broader even than the current entire-file radius of 79 files, and its vocabulary/scope was larger; this snapshot strictly uses the four signals on the gate surface                                                                                                 |
| Characterization strong signal | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                     | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gate's authority                                                                                                                                                                        |
| Weak assertions                | 473 (14%)                     | See the TSV “assertion summary” column                                                                         | The counting unit differs: 0.6-2 counted by the pattern “only asserts is_ok/is_some”; this snapshot uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                              |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly overstated**: Under the old criterion, 2,403
   entries were classified as “clause/keep.” The sample measured an incorrect-citation rate of 50%
   (95% interval 35%–65%)—“citation” and “citation supports the assertion” are different things, but
   the old criterion treated the former as the latter. (This sampling audit was abolished and
   deleted in 0.6-19; its conclusion is retained. See “Sampling Audit Abolition” below for the
   reason for deletion.)
2. **After tightening, approximately 1,202 entries genuinely have clause support** (range 846–1557);
   the rest either await verification or should originally have been adjudicated by the history
   gate/proof gate.
3. **The retirement surface is unrelated to clause errors**: The 136 candidates were unrelated to
   clauses (no assertions/weak assertions); 21 entries were retired in the first batch and 11 in the
   second, followed by a generator correction of +1, the third batch at −2, criterion corrections in
   0.6-15 at −3, a redundant-scan correction at −1, the fourth batch at −1, and the fifth batch at
   −1,353 (using the mechanical rule “for the same symbol and result category, keep only the
   strongest entry”), reducing the candidates to 61. The fifth-batch retirement volume by gate was:
   clause 902 · pending adjudication 428 · proof 23 · history 0 · neither passes 0—**not a single
   entry from the history gate or the zero-assertion line was reduced**.
4. **The history gate is the largest legitimate source of keeps** (313 entries): It demonstrates
   that “pinning down a real incident” is more reliable than “copying a sentence from an RFC.”

## First Retirement Batch (Executed 2026-11-06)

**Batch 1: Of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail** under
Part Seven of coding-rules: no clause gate, no history gate, and no assertions at all in the body).
The per-test adjudication and “same-slot coverage” are provided by the 0.6-11a decision table (21
deleted / 5 kept); this page does not repeat the reasons and records only the execution result.

- **21 retired** (`normalizer.rs`: 2; `reducer.rs`: 19): `test_normalizer_with_config`,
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
  commit), so `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed 2026-11-06)

**Batch 2: Of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 were kept** (a single directory cluster = the Pratt prefix parser module;
criterion = all **three gates fail** under Part Seven of coding-rules: no clause gate, no history
gate, and the body contains only weak assertions such as `is_some()` / `is_none()`—neither binding
power nor the parse result is locked down).

The difference from the first batch must be stated clearly: These tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion
increment,” not “no assertions”—each test selected for deletion identifies a **replacement coverage
test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and has stronger assertions (it locks down the AST shape instead of merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message (Task 0.6, second test-retirement batch) for the
  item-by-item reasons. There are two categories of reason for keeping them: **the proof gate
  applies** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  sole **unit-level** walkthrough points for their corresponding facts, and the repository has no
  second unit test that observes them), and **the history gate applies** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncated the function body when it encountered braces inside literals — fixed.**

The old implementation found function bodies by balancing braces and did not distinguish real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated at the end of the file, causing the “assertion summary”
to capture the rest of the file (`matchesx11 assertx24 …`) and the entry to be bucketed as “pending
adjudication” rather than “retirement candidate”—**the wrong bucket**.

Fix: Added `mask_noncode`, which first replaces the contents of string literals / character literals
/ line comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`)
with spaces (newlines remain unchanged, so line and row counts do not change), and then balances the
braces. **The mask is used only to find function-body boundaries**; assertion statistics and the
history gate still read the original source, and the criterion itself has not been relaxed.
`--selftest` now has four cases (paired/unpaired braces in ordinary strings, braces in raw strings
and block comments, and braces in character literals), each followed by a sentinel test—the old
implementation extracted all four boundaries incorrectly, while the new implementation gets all four
right.

### Tests Affected by the Same Bug: 11 Entries

Counting method: Compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced literals directly, while the new implementation
balances after masking). Any entry with different boundaries was affected. Among all 3,413 tests in
the repository, the old implementation extracted the boundaries incorrectly for **11**:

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

### Before/After Bucket Differences: 2 Entries

Of the other 9 entries, **8 affected only the “assertion summary” column** (the bucket was
unchanged), while **1 did not change even the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contains no assertion token). The eight summary changes are itemized in the commit
message.

| Test name                   | File                                          | Old bucket                                  | New bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number, issue/regression/defect/incident ⇒ neither the clause gate nor the history gate applies, and the body contains only an `is_some()`-style weak assertion ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires human review)                                                           |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” incorrectly classifying it under the history gate; the real function body contains none of these terms ⇒ the history gate no longer applies; the file header has a verifiable reference (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches, but it has not been confirmed by the sampling audit ⇒ pending verification |

The distribution changed accordingly: clause 1713 → 1714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2121 → 2122 · pending adjudication 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changed only the
implementation of the criterion, not any test.

## Third Retirement Batch (Executed 2026-11-07)

**Batch 3: The 5 retirement candidates under `src/middle/passes/codegen/tests/` were adjudicated one
by one; 2 were retired and 3 were kept.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates fail** under Part Seven
of coding-rules.)

This batch follows the **keep criterion** established by the previous batch: A unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests belong to
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **verbatim
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the "`execute_module` entry
    path returns non-Void," but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    entry). “Looking up a name that was never inserted” and “looking it up after it was popped”
    follow the same path in `SymbolScopeManager::lookup` (walk `scope.get(name)` and return `None`
    when not found) ⇒ this entry adds zero coverage. Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that
    “executes directly without going through serialization” (the serialized variant is a different
    path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent
    overflow checks and does not cover this function; no second test in the repository drives
    `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard makes it
    fail), not merely proof that it “did not panic.”
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### Census Blind Spot Found in This Batch (**Fixed in 0.6-15**, see “Generator Criterion Correction” below)

The census's “delegated assertion” recognition pattern `\b(assert|check)[A-Za-z_]*\s*\(` **could not
match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` **was not recognized as an assertion**— 2 of the 5 candidates in this
batch were consequently misbucketed as “no assertions at all in the body.”

After reviewing all 15 “neither passes” entries item by item (widening helper names to include
digits and additionally recognizing the `match` + `panic!` form), **4 actually contained
assertions**—3 were the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but the test does assert). The other 11 genuinely contain no
assertions at all.

**Taking these 4 directly based on the machine's “neither passes” result would wrongly delete tests
with criteria**—the item-by-item human adjudication in this batch prevented that; the generator-side
fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411) and
changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “having no assertions at all in the body.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in one of the arms, so the `assert!` macro is not lexically visible (test-specification rule 6.1
   requires `assert!(matches!(...))`, but existing code contains this form). Recognition method:
   scan the expression after the `match` keyword up to the first `{`, determine the block boundary
   by **balancing braces**, and require `panic!(` to occur within the block. **The judgment is
   performed on masked lines**— braces in strings and comments do not participate in balancing, and
   `panic!` in a comment is not treated as an assertion.

### Bucket Differences: 3 Entries (Gate and Disposition Changed)

| Test name                                           | File                                           | Old bucket                            | New bucket                                  | Basis                                                                                                                                                                                                                                                     |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage power |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                  |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip entry)                                                                                                                                                                                                        |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition were
unchanged): Most summaries gained `match_panicxN` (the body contains a `match` + `panic!` form), and
4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries; `src/package/tests/cache.rs`:
1 entry—helper names containing digits).

**The relaxation changes only the “neither passes” tier**: This tier is the machine's **confident
verdict** (not a single assertion in the body), and the criterion is a hard requirement; “retirement
candidate” is only a pool awaiting manual review, so the size of that pool is not a verdict. As a
result: neither passes 14 → 11 · pending adjudication 923 → 926; disposition retirement candidate
103 → 100 · pending adjudication 411 → 414.

### Item-by-Item Review of the Existing 11 “Neither Passes” Entries

After reading the original source of all 11 repository-wide “neither passes” entries, **all 11
genuinely contain no assertions at all** (including no `assert*` / `check*` helper, no `match` +
`panic!` form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                           |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, guaranteeing only that it does not crash                             | Genuinely no assertions (proves only that it did not panic) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` values, obtains their contexts, and discards them                 | Genuinely no assertions                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertions (proves only that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (proves only that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (proves only that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (within the wasm32 cfg gate)                            | Genuinely no assertions                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                     |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were **kept in the
0.6-11a decision table because no replacement coverage could be identified**; this review reaches
the same conclusion.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were read from the 88 “newly recognized as assertions” entries using a fixed seed
(20261107), confirming that they really assert:

| Spot-check entry                                            | File                                                 | Assertion in the original source                                                                                                                         |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` assertions in the matching arm, with `panic!("Expected AssocType")` in the nonmatching arm                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` in the nonmatching arm                       |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type, with `panic!("不是 Dynamic 变体…")` in the nonmatching arm                                |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` in the nonmatching arm                             |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` assertions in the matching arm verify the error code and message, with `panic!("不是 Disproved…")` in the nonmatching arm |

All 5 assert a concrete value or variant (replacing the implementation with another correct path
makes them fail)—**the relaxation did not go too far**. The reverse controls were also added to
`--selftest`: a `match` without `panic!`, and a `panic!` that occurs only in a comment; neither may
be recognized as an assertion.

### The Criterion Has Teeth (Developmental Proof)

When the generator was rolled back to the old implementation (`HELPER_RE` without digits + `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **failed**, with exit code 1;
the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores everything as
a whole.

## Fourth Retirement Batch (Executed 2026-11-07)

**Batch 4: Of the 10 “retirement candidates” in the directory cluster `src/backends/interpreter/`
(the interpreter backend's test directory), 1 was retired and 9 were kept** (a single directory
cluster; three files were read in one pass before adjudication: `tests/bytecode_load.rs`: 4 entries
· `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4 entries). Criterion = the **three
gates** under Part Seven of coding-rules; keep criterion = “a unit-level observation point can only
be replaced by another unit test, while corpus/integration tests belong to the process-boundary
layer”; **deletion must identify a concrete replacement coverage test name; if one cannot be
identified or understood, the entry is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, performs one
  additional step, and then obtains `capture_stack`), and its assertions are **strictly stronger**:
  It asserts that the stack is nonempty and that `stack[0].function_name == "main"` (pinning the
  top-of-stack position), whereas the listed entry asserts only
  `stack.iter().any(|f| f.function_name == "main")` (any position is sufficient) —the former being
  true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—After reading each one, they are each
  the **sole unit-level observation point** for a property (the magic-number and version branches of
  load are distinct, as are the YXBC routing layer, the Some/None sides of Weak, stepping with no
  frames, step_out popping the stack, and the stack being empty after the run completes); no
  replacement unit test could be identified ⇒ they are kept under the hard requirement. See the
  commit message for the item-by-item basis (the decision table is not included on this page).
- **Numbers**: Repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` 1
  line, `+#[test]` 0 lines; the dominating test `test_capture_stack_during_execution` passes on its
  own. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 · clause 1713 · history
  313 · proof 447 · neither passes 11 · pending verification 2121 · keep 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed 2026-11-07)

**Batch 5: 1,353 unit tests were retired in bulk using the mechanical rule “for the same symbol and
result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single E2E test under `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without item-by-item argument)**:
  - Tested symbol = a repository-internal symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by repository-internal path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only checking ok / only checking err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; within a group of equal strength, keep the
    first one to appear in the file.
  - If a test asserts multiple categories (making the primary category indeterminable), **keep it**;
    do not guess.
- **Three exceptions (not one entry was reduced)**: ① The name or comment names `issue #` /
  regression / defect / incident (history gate); ② A symbol has only one test (deleting it would
  leave the symbol without a unit-level observation point); ③ `#[should_panic]` is the symbol's only
  should_panic use case. History gate 313 and “neither passes” 11 both had **0 entries retired**.
- **Numbers**: Repository-wide `#[test]` 3408 → 2055; 1,353 deletions = `git diff` counts `-#[test]`
  1353 lines, `+#[test]` 0 lines. Census (by gate, current values after the 0.6-19 sampling audit
  was abolished): clause 808 · history 313 · proof 424 · pending adjudication 499 · neither
  passes 11. Census (by disposition, current values): keep 737 · pending verification 1054 · pending
  adjudication 203 · retirement candidate 61. The retirement volume in this batch by gate was:
  clause 902 · pending adjudication 428 · proof 23 (0.6-19 reclassified 9 “audit-confirmed genuine
  support” entries as pending verification, so the current values by gate/disposition differ from
  those at the fifth-batch close).
- **Cleanup alongside deletions**: Helpers used only by deleted tests, imports that became invalid,
  and struct fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries originally classified as “keep”
  by the census were still deleted by this batch's rule—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain terms**
  such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries whose
  clause support had been confirmed by the audit. This batch followed the closed list of three
  card-level exceptions and did not additionally protect these two categories; to restore them,
  simply fill them back according to the keep/delete table on this page.
- **Failure and abolition of the sampling audit**: The 40-entry sample was drawn from the test pool
  using a fixed seed. After the fifth batch retired tests, 38 entries in the original sample no
  longer existed, so the audit's `--check` always reported “missing 38 entries, extra 38 entries.”
  This sampling audit was abolished and deleted in 0.6-19 (the script, data file, and the
  generator's dependency on it were all removed); see “Sampling Audit Abolition” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed 2026-11-26)

**Batch 6: The mechanism rollback in the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while 4 prohibition-criterion entries had never been checked in.** This
batch does not adjudicate “should these remain?” according to the three gates. Instead, the
mechanism under test was **rolled back as a whole**: The first six rounds before 4.9.9 wrote
criteria for downstream ambiguity mechanisms (candidate-provider precedence / candidate-signature
comparison / owner-compatibility inference / IR-side named-argument fallback / the E5006 prohibition
at the import-name resolution point), and those criteria were retired along with the mechanism—there
is no longer any subject under test. Such deletions are recorded as a “batch” under coding-rules 7.3
and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 entries → 2 (28 deleted: 27
    downstream-mechanism criteria from the first six rounds and 1 alias-import named-argument
    criterion). The 2 retained entries pin down the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: All 4 E5006 prohibition-criterion entries were
    retired—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor
    that version's checked-in table included it; after the prohibition was withdrawn there was no
    subject under test, so this batch does not reduce the checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture's
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline is stated separately: **relative to the direct parent commit
    `ac810e97`, it changes from 405 → 404 lines** (the intermediate state contained the fixture);
    **relative to the pre-4.9.9 baseline `08ccacc5`, it changes from 403 → 404 lines** (+1 base
    fixture `named-args-cross-unit-method`; the retired `alias-overload` never entered the final
    history).
- **Which gate applies**: The 2 retained entries satisfy the **history gate** (they pin down a real
  defect registered in 4.9.9: cross-unit named arguments cannot obtain the declaration-time
  parameter name, leaving `E1014 available` empty); among the 28 retired entries, the mechanism
  criteria newly added in the first six rounds were mostly under the history gate, but the deletion
  reason in this batch is **not** the three gates (it is not a judgment that they were worthless);
  the mechanism under test was rolled back.
- **Replacement coverage**: Cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable in the public syntax and is a defensive
  guard that the unit test protects against accidental deletion).
- **Numbers** (after this batch was regenerated): Repository-wide `#[test]` 2680 entries / 334
  files; the previous checked-in table had 2688 entries → the current tree has 2680 entries (−8);
  the current tree has 1 entry absent from the old table, the old table has 9 entries absent from
  the current tree, and 0 same-key rows had their content recomputed.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Sampling Audit Abolition (0.6-19)

**Criterion**: The sampling audit (0.6-10) measured the “real support rate” of clause citations, but
the keep rule after 0.6-18 no longer examines citations (it changed to “for the same symbol and
result category, keep only the strongest entry,” reducing the test pool from 3408 to 2055). Of the
original 40 sampled entries, 38 no longer existed, so the audit's `--check` always reported “missing
38 entries, extra 38 entries”—keeping it would produce a permanent alarm. It was therefore
**abolished and deleted**.

**What was deleted**: The sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample using a fixed seed) and its JSON data file (the item-by-item decisions and bases for
those 40 entries).

**The generator's dependency was removed at the same time**: The generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause citations no longer have an “audit-confirmed” tier** and always fall into “clause /
pending verification.”

**Distribution change** (repository-wide `#[test]` 2055 entries, **none changed**; the TSV was
regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuine support
moved back to pending verification); pending verification 1045 → 1054; by gate: clause 811 → 808,
pending adjudication 496 → 499 (the others are unchanged: history 313 · proof 424 · neither passes
11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Rerun and Self-Test

```bash
python scripts/dev/test-gate-census.py            # Recalculate and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical judgment; its boundaries are stated explicitly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with one of these two prefixes,
  it will be misclassified as “no assertions”—the first batch's 26 entries (21 retired / 5 kept) and
  the second batch's 18 entries (11 retired / 7 kept) had their function bodies manually reviewed
  one by one.
- **Function-body boundaries (fixed in 0.6-13)**: When finding function bodies, the generator
  balances braces; braces in string/character literals and comments can throw off the balance and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated at the end of the file, causing the “assertion summary” to capture the rest of the
  file and the entry to be bucketed as “pending adjudication” rather than “retirement candidate.” It
  now masks non-code regions (string/character literals / line comments / block comments / raw
  strings) before balancing the braces; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such a call would
  be misclassified as “having no assertions at all in the body.” At the time, 4 of the repository's
  15 “neither passes” entries actually contained assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: Any test that fails both gates falls only into “pending
  adjudication” or “retirement candidate”; the generator does not declare that it “should be
  deleted.”
- **No cross-file deduplication**: Completely duplicate tests are not identified in this table
  (0.6-2 measured them at only 1%, so they do not constitute a retirement surface).
- **Every clause citation is pending verification**: A verifiable section number in the file header
  only means that the test can be matched to a specifically identifiable clause; it does not mean
  that the citation supports the assertion. The machine does not judge whether it does, so even a
  clause match only reaches “pending verification”; it must be verified by a human before the test
  can be kept.

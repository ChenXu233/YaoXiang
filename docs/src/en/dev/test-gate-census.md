---
title: 'Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a reproducible, test-by-test decision
table. A sample audit of the clause gate (40 entries) once measured the proportion of entries that
“cited a clause but could not support their assertions” and thereby **tightened the criteria**. That
audit was abolished and deleted in 0.6-19. **This page and the generator itself are read-only and do
not modify tests**; test retirement is performed in batches (one commit per batch, revertible as a
whole with `git revert`), and the results are recorded in the per-batch retirement subsections below
and in the commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                     |
| ----------------------------------- | ------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Test-by-test decision table (2848 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                                 |

## Criteria

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2848** (356 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                              | Meaning of a Hit                                     |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause entry** appears within the first 25 lines of the file header: a section-number form such as `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are assessed together with their parent `mod.rs`                                                                                                                                                                                         | The test corresponds to an identifiable clause       |
| History gate                      | The test body, function doc comment, or **file header** names an actual failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                                                                  | The test pins an incident that has actually occurred |
| Proof gate                        | **Cannot be determined by machine** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, every test that passes neither of the first two gates is classified as “Undecided”, not automatically as “Neither gate applies”; the only exception is a body with **no assertions at all** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Can only yield “Undecided” or “No assertions”        |

Rationale for tightening: the clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2403 entries were classified as “Keep”. An actual measurement of a 40-entry
stratified sample in 0.6-10 showed that **half of the citations could not support the assertions**
(incorrect-citation rate: 50%, 95% interval: 35%–65%)—this measurement was the **direct reason for
abandoning the practice of keeping a test based on a single citation**. After tightening, only the
section-number form is accepted, and **having a citation still does not mean that the citation
supports the assertion**—all clause citations stop at “Pending verification”. (The sample audit was
abolished and deleted in 0.6-19: as test retirement reduced the audit pool, 38 entries from the
original sample no longer existed, and `--check` always reported “missing 38, extra 38”; the
conclusion was retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository’s convention is to write “Regression
background: issue #N” in the file header and not repeat it in each test’s comment. Looking only at a
test’s own comments would miss the history of the entire file (measured: 7 entries within the test’s
own radius, 291 entries within the file-header radius).

### Categories That Are Never Retired

The following tests are **always “Keep”** and do not enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surfaces);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and operating across a process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                        |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the history gate hits, or the proof gate applies (spec-shaped directories / current-state anchor names)                                                                        |
| Pending verification | A clause is cited (with a section number, or with an entire RFC but no section number), but the citation has not been manually confirmed—it must be verified by a person before it can be kept |
| Retirement candidate | Neither gate applies, and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                     |
| Undecided            | Neither gate applies, but there are strong assertions; the machine does not reach a conclusion                                                                                                 |

## Distribution (Regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display accounting and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                                 | Count    |
| ------------------------------------------------------------------------------------ | -------- |
| Clause (with a verifiable entry)                                                     | 1068     |
| History                                                                              | 620      |
| Proof (spec-shaped criterion surface / current-state anchors)                        | 583      |
| Undecided (neither of the first two gates applies; proof gate awaiting human review) | 571      |
| Neither gate applies (no assertions at all in the body)                              | 6        |
| **Total**                                                                            | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1203** | 737 (+466)                        |
| Pending verification | 1349     | 1054 (+295)                       |
| Undecided            | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2848** | 2055 (+793)                       |

Breakdown of the keeps: 1203 = 583 through the proof gate (526 spec-shaped criterion surfaces + 57
current-state anchors) + 620 through the history gate. File-level accounting: the clause gate covers
**129** of the 356 test files.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
pre-4.9.11 stored table (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards, four
substantive hkt criteria, ghost arguments/conflict sets/ignored fields and other P3 criteria), and
none were removed; renamed entries were recalculated under the same name. There are 2830 rows, with
every key recorded in the TSV.

The latest full regeneration (after the 4.9.11 type-representation consolidation) produced 2830
rows, matching the current tree key by key (`--check` exits with 0).

### Two Accounting Changes When 0.6-19 Tightened the Criteria

1. **Structure of the keeps**: 737 = 424 through the proof gate (390 spec-shaped criterion
   surfaces + 34 current-state anchors) + 313 through the history gate. Of the original 2897
   entries, the 2121 that had previously been kept “on the strength of a single citation” are now
   pending verification. After the 0.6-19 sample audit was abolished, the 9 entries that had been
   classified as “Keep” because the audit had confirmed genuine support were also moved to pending
   verification—clause citations no longer have an “audit-confirmed” tier.
2. **History gate 47 → 313**: these are not new histories, but a **relabeling into the proper
   category**. In 0.6-9, entries that hit both the clause and history gates were recorded under the
   clause gate. After tightening, a clause hit no longer automatically resulted in a keep, so the
   history gate had to catch those entries; their count was therefore folded into the history gate.
   The total number of keeps was unaffected (the tests in this batch were also kept in 0.6-9).

File-level accounting at the time: of 285 test files, **136** had a verifiable section number in the
file header (the old criterion in 0.6-9 yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. Each difference is explained
below:

| Item                           | 0.6-2 Survey                  | This Run                                                                                                                                | Reason for the Difference                                                                                                                                                                                                                                                                       |
| ------------------------------ | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3443                          | 2055                                                                                                                                    | Two entries were added after 0.6-2 (check-criteria regression tests for E3005 and E3022); 21 no-assertion tests were then removed under the first list, 11 weak-assertion tests under the second list, 2 under the third list, 1 under the fourth list, and 1353 under the fifth list; net −388 |
| Number of test files           | 296                           | 285                                                                                                                                     | The fifth batch removed 11 entire files                                                                                                                                                                                                                                                         |
| Clause gate                    | 227 files (77%)               | 136 files after tightening; 808 entries                                                                                                 | The criterion was tightened from “the word appears” to “a section number such as `§<number>` is present”, so the file count was nearly halved; the fifth batch retired 902 entries, and the abolition of the sample audit in 0.6-19 moved another 9 entries from “Keep” to pending verification |
| History signals                | 442 entries / 148 files       | 313 entries in the gate; three radii: 7 in the test itself / 291 in the file header (38 files) / 1218 across the entire file (79 files) | The 148 files in the 0.6-2 survey exceeded even the 79 files found with the entire-file radius in this run, because its vocabulary and scope were broader; this run strictly applies the four gate-criterion signals                                                                            |
| Strong characterization signal | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                                            | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the criteria’s authority                                                                                                                                                                     |
| Weak assertions                | 473 (14%)                     | See the “Assertion Summary” column in the TSV                                                                                           | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; this run performs lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                             |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The clause gate had previously been substantially overstated**: under the old criterion, 2403
   entries were classified as “Clause/Keep”, and the sample audit measured an incorrect-citation
   rate of 50% (95% interval 35%–65%)—“citation” and “citation supports the assertion” are different
   things, and the old criteria treated the former as the latter. (The sample audit was abolished
   and deleted in 0.6-19; its conclusion was retained. See “Abolition of the Sample Audit” below for
   the reason.)
2. **After tightening, approximately 1202 entries had genuine clause support** (range: 846–1557);
   the rest either await verification or should have been adjudicated through the history gate/proof
   gate from the outset.
3. **The retirement surface was unrelated to mis-cited clauses**: the 136 candidates were unrelated
   to clauses (no assertions/weak assertions). The first batch had retired 21 entries, the second
   11; the generator correction added 1, the third batch removed 2, the 0.6-15 criteria correction
   removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed
   1353 under the mechanical rule “for the same symbol and result category, keep only the strongest
   entry”, leaving 61 candidates. The fifth batch’s retirement count by gate was: Clause 902 ·
   Undecided 428 · Proof 23 · History 0 · Neither gate applies 0—**not one entry from the history
   gate or the zero-assertion line was lost**.
4. **The history gate was the largest legitimate source of keeps** (313 entries): it demonstrates
   that “pinning an actual incident” is more reliable than “copying a sentence from an RFC”.

## First Retirement Batch (Executed on 2026-11-06)

**Batch 1: 21 of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/` were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates** in Part Seven
of coding-rules fail: no clause gate, no history gate, and no assertions in the body). The
test-by-test decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21
deletions / 5 keeps); the reasons are not repeated here, only the execution results are recorded.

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
  commit), so `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed on 2026-11-06)

**Batch 2: 11 of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`
were retired and 7 were kept** (a single directory cluster = the pratt prefix-parsing module;
criterion = all **three gates** in Part Seven of coding-rules fail: no clause gate, no history gate,
and the body contains only weak assertions such as `is_some()` / `is_none()`—neither binding power
nor the parse result is pinned down).

The difference between this batch and the first must be made clear: these tests **do contain
assertions** and are not empty tests. The reason for retirement is “all three gates fail + zero
criterion increment”, not “no assertions”. Every test selected for deletion identifies a
**unit-level replacement coverage test in the same module** by name.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes stronger
  assertions (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, plus `test_grouped_expr` / `test_tuple` / `test_list_literal` /
  `test_list_empty` / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reason for each is recorded in the commit message (Task 0.6, second
  test-retirement batch). There are two categories of reason: the **proof gate applies** (the first
  three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole **unit-level**
  checkpoints for the corresponding facts, and no second unit test in the repository observes them),
  or the **history gate applies** (`break_removed` / `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncated the function body when it encountered braces inside literals—this has been
fixed.**

The old implementation obtained the function body by balancing braces and did not distinguish real
code from braces inside string/char literals or comments. Forms such as `tokenize("{")` are common
in Rust source, so the balance was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, and the “Assertion Summary”
captured the rest of the file (`matchesx11 assertx24 …`), causing it to be classified as “Undecided”
rather than “Retirement candidate”—**a misclassification**.

The fix adds `mask_noncode`, first replacing the contents of string literals, char literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines, line numbers, and line counts), and only then balancing
braces. **The mask is used solely to locate function-body boundaries**; assertion statistics and the
history gate still read the original text, and the criteria themselves have not been relaxed.
`--selftest` adds 4 cases (paired/unpaired braces in ordinary strings, braces in raw strings and
block comments, and braces in char literals), each followed by a sentinel test—the old
implementation obtained the wrong boundary in all 4 cases, while the new implementation obtains the
correct boundary in every case.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (the old implementation balanced raw literals, while the new implementation balances
them after masking). Any entry whose boundaries differ is affected. The old implementation obtained
the wrong boundaries for **11** of the repository’s 3413 tests:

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

Of the other 9 entries, **8 affected only the “Assertion Summary” column** (their bucket did not
change), and **1 did not even change the summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, which contains no assertion keyword). The 8
summary changes are listed individually in the commit message.

| Test Name                   | File                                          | Old Bucket            | New Bucket                           | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | --------------------------------------------- | --------------------- | ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Undecided / Undecided | Undecided / **Retirement candidate** | The real function body contains only `assert!(state.prefix_info().is_some())`, a weak assertion; neither the file header nor the function body has a § section number or an issue/regression/defect/incident ⇒ neither the clause gate nor the history gate applies, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                 |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep        | Clause / **Pending verification**    | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident”, incorrectly triggering the history gate; the real function body contains no such wording ⇒ the history gate no longer applies; the file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate hits, but the citation has not been confirmed by the sample audit ⇒ Pending verification |

Clause-gate hits are now classified only as pending verification, not as keeps.

The distribution changes accordingly: Clause 1713 → 1714 · History 314 → 313 · Keep 776 → 775 ·
Pending verification 2121 → 2122 · Undecided 412 → 411 · Retirement candidate 104 → 105. **The
repository-wide `#[test]` count remains unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed on 2026-11-07)

**Batch 3: the 5 retirement candidates under `src/middle/passes/codegen/tests/` were adjudicated
test by test; 2 were retired and 3 were kept.** (a single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates** in Part Seven of
coding-rules fail.)

This batch continues the **keep criteria** established by the preceding batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests operate at
the process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the “`execute_module` entry
    path returns non-Void”, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file strictly covers it:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test).
    Looking up a name that was never inserted and failing to find it after it was popped follow the
    same path in `SymbolScopeManager::lookup` (walk each `scope.get(name)` and return `None` when
    not found) ⇒ this test adds zero increment. Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    “not go through serialization to execute directly” (the serialization variant is a different
    path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execute).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit observation point for the `id > 255`
    rejection branch of `OperandResolver::to_reg` (the bytecode layer has independent overflow
    checks and does not cover this function; no second test in the repository drives `to_reg` out of
    range). `is_err()` is a discriminating assertion (removing the guard would make it fail), not
    merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### Census Blind Spot Discovered in This Batch (**Fixed in 0.6-15**, See “Generator Criteria Correction” Below)

The census’s recognition of “delegated assertions”, `\b(assert|check)[A-Za-z_]*\s*\(`, could not
match helpers whose names contain digits: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion— causing 2 of the 5 candidates in
this batch to be misclassified as “no assertions in the body”.

After all 15 repository-wide “Neither gate applies” entries were reviewed individually (by allowing
digits in helper names and additionally recognizing the `match` + `panic!` form), **4 did in fact
contain assertions**—3 were the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (a `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does in fact assert). The other 11 truly contained no
assertions.

**Taking these 4 entries directly from the machine’s “Neither gate applies” category would have
wrongly deleted tests with criteria**—the human review in this batch prevented that; the
generator-side fix is described in “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: digits in helper names, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411); it
changes only how the generator recognizes whether a body contains an assertion.

### What Was Fixed

1. **Digits are now permitted in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names containing digits, such as `assert_slot_is_42(&interp)`, so a test
   containing such a call was treated as “having no assertions in the body”.
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in one of the arms, so the `assert!` macro is not visible lexically
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but this form exists in the
   existing code). Recognition method: scan the expression from the `match` keyword to the first
   `{`, which opens a block; determine the block boundary by **balancing braces**, and only then
   treat it as an assertion if `panic!(` appears in the block. **The decision is made on masked
   lines**— braces in strings and comments do not participate in the balance, and `panic!` in a
   comment is not treated as an assertion.

### Bucket Differences: 3 (the gate and disposition changed)

| Test Name                                           | File                                           | Old Bucket                                  | New Bucket            | Basis                                                                                                                                                                                                                                                   |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------------- | --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither gate applies / Retirement candidate | Undecided / Undecided | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now treated as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither gate applies / Retirement candidate | Undecided / Undecided | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern could not match it; it is now recognized as an assertion                                                                                |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither gate applies / Retirement candidate | Undecided / Undecided | The same applies (the serialization-round-trip entry)                                                                                                                                                                                                   |

A further **77 entries changed only the “Assertion Summary” column** (their gate and disposition did
not change): most summaries gained `match_panicxN` (the body contains a `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs`, 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “Neither gate applies” bucket**: this bucket is the machine’s
**confident verdict** (there is not a single assertion in the body), and its criterion is a hard
requirement; “Retirement candidate” is only a pool awaiting manual review, so the size of that pool
is not a verdict. As a result: Gate Neither gate applies 14 → 11 · Undecided 923 → 926; Disposition
Retirement candidate 103 → 100 · Undecided 411 → 414.

### Review of the Existing 11 “Neither Gate Applies” Entries

After all 11 repository-wide “Neither gate applies” entries were read and reviewed against the
original source, **all 11 truly contained no assertions** (including no `assert*` / `check*`
helpers, no `match` + `panic!` form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, which only guarantee that it does not crash                          | Truly no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains the context, and discards it                   | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Truly no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the four in reducer.rs) were kept by the 0.6-11a
decision table because it **could not identify replacement coverage**; the conclusion of this review
is consistent with that result.

### Reverse Sample: Did the Relaxation Go Too Far?

Five entries were selected with the fixed seed (20261107) from the 88 entries newly recognized as
assertions, and their original source was read to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertion in the Original Source                                                                                                                  |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of `match`, with `panic!("Expected AssocType")` if it does not match                                   |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` if it does not match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing the constraint type in the matching arm, with `panic!("不是 Dynamic 变体…")` if it does not match                       |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` if it does not match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message, with `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment,
must both not be recognized as assertions.

### The Criteria Have Teeth (Developmental Proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits + `match` +
`panic!` recognition disabled), the newly added `--selftest` cases **all turned red** and the exit
code was 1; the new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores them as a
whole.

## Fourth Retirement Batch (Executed on 2026-11-07)

**Batch 4: 1 of the 10 “retirement candidates” in the directory cluster `src/backends/interpreter/`
(the interpreter backend’s test directory) was retired and 9 were kept** (a single directory
cluster; all three files were read before adjudication: `tests/bytecode_load.rs` 4 entries ·
`tests/weak.rs` 2 entries · `executor/tests/debug.rs` 4 entries). Criterion = the **three gates** in
Part Seven of coding-rules; keep criteria = “a unit-level observation point can only be replaced by
another unit test; corpus/integration tests operate at the process-boundary layer”; **a deletion
must identify a specific replacement coverage test by name, and if none can be identified or
understood, the entry is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step, then
  obtain `capture_stack`), and its assertion is **strictly stronger**: it asserts that the stack is
  non-empty and that `stack[0].function_name == "main"` (pinning the top position), whereas the
  listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading their original source
  individually, each is the **sole unit observation point** for some property (the two distinct load
  branches for magic/version, the YXBC routing layer, the Some/None sides of Weak, stepping with no
  frame, step_out popping the stack, and running to completion with an empty stack), and no unit
  test capable of replacing them could be identified ⇒ kept under the hard requirement. The basis
  for each is recorded in the commit message (the decision table is not included in this page).
- **Numbers**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominant replacement, `test_capture_stack_during_execution`,
  passed on its own. Census: Retirement candidate 99 → 98 · Undecided 925 → 924 · Clause 1713 ·
  History 313 · Proof 447 · Neither gate applies 11 · Pending verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed on 2026-11-07)

**Batch 5: 1353 unit tests were retired in bulk under the mechanical rule “for the same symbol and
result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single entry on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without individual justification)**: for the same tested symbol and
  the same assertion-result category, keep only the entry with the strongest assertion and delete
  the rest.
  - Tested symbol = a repository symbol called in the test body (including one level of propagation
    through a helper function in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by repository path and are
    not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong, keep the
    first one in the file.
  - If a test asserts multiple categories (making the primary category indeterminate), **keep it**
    rather than guess.
- **Three exceptions (not one was removed)**: ① the name or comment names `issue #` / regression /
  defect / incident (history gate); ② a symbol has only one test (removing it would leave the symbol
  without a unit observation point); ③ a `#[should_panic]` test is the symbol’s only should_panic
  case. **Zero of the 313 history-gate entries and zero of the 11 “Neither gate applies” entries
  were retired.**
- **Numbers**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  1353 lines and `+#[test]` 0 lines. Census by gate (current values after the 0.6-19 abolition of
  the sample audit): Clause 808 · History 313 · Proof 424 · Undecided 499 · Neither gate applies 11.
  Census by disposition (current values): Keep 737 · Pending verification 1054 · Undecided 203 ·
  Retirement candidate 61. This batch’s retirement count by gate was: Clause 902 · Undecided 428 ·
  Proof 23 (0.6-19 reclassified 9 entries that had been “audit-confirmed as genuinely supported” as
  pending verification, so the current values by gate/disposition differ from those when the fifth
  batch was closed).
- **Cleanup alongside the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: the batch’s rule deleted 29 entries that
  the census had originally classified as “Keep”—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false positives for domain terms such
  as “guard” or “preserves”, for example `test_while_guard_scope_balanced`) and 6 entries whose
  clause support had been confirmed by the audit. This batch was executed according to the closed
  list of the three exceptions above; these two categories were not separately protected. To restore
  them, fill them back using the Keep/Delete comparison table on this page.
- **Failure and abolition of the sample audit**: the 40-entry sample was selected from the test pool
  using a fixed seed. After the fifth batch’s retirement, 38 entries from the original sample no
  longer existed, so the audit’s `--check` always reported “missing 38, extra 38”. The sample audit
  was abolished and deleted in 0.6-19 (the script, data file, and generator dependency on it were
  all removed); see “Abolition of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed on 2026-11-26)

**Batch 6: mechanism rollback from the 4.9.9 narrowing round—28 tests that were deleted together
with their mechanism were retired, and 4 prohibition criteria had never entered the repository.**
This batch does not use the three gates to decide whether a test “should be kept”; instead, the
mechanism under test was **rolled back as a whole**. Before 4.9.9, six rounds had written criteria
for downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / import-name resolution-point E5006
prohibition). Those criteria were retired along with the mechanism—there is no mechanism and
therefore no subject under test. These deletions are recorded as a “batch” under coding-rules 7.3
and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 entries → 2 (28 deleted: 27 criteria for
    downstream mechanisms from the first six rounds
    - 1 criterion for named arguments in alias imports). The retained 2 pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit and was included in
    neither the parent commit nor that version’s stored table; after the prohibition was withdrawn,
    there was no subject under test, so this batch does not reduce the stored table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture’s
    behavior no longer holds); the same-named corpus-difference baseline entry was deleted in the
    same batch. The baselines are accounted for separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had included the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applied**: the retained 2 entries = **history gate** (they pin an actual defect
  registered in 4.9.9: cross-unit named arguments could not obtain the declared formal-parameter
  names, leaving `E1014 available` empty); most of the 28 retired entries were previously
  history-gate entries, but the reason for this batch’s deletion is **not** the three gates (it is
  not a judgment that they were worthless); their mechanism was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the retained 2
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable under the public syntax and is a
  defensive guard, so the unit test exists only to prevent its accidental deletion).
- **Numbers** (after this batch was regenerated): repository-wide `#[test]` 2680 entries / 334
  files; the previous stored table had 2688 entries → the current tree has 2680 entries (−8); the
  current tree has 1 entry absent from the old table, the old table has 9 entries absent from the
  current tree, and 0 same-key rows had their contents recalculated.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Abolition of the Sample Audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the actual support rate of clause citations, but
the retention rules after 0.6-18 no longer examine citations (they changed to “for the same symbol
and result category, keep only the strongest entry,” reducing the test pool from 3408 to 2055). Of
the original 40 entries in the sample, 38 no longer existed, so the audit’s `--check` always
reported “missing 38, extra 38”—keeping it would only produce continuous alarms. It was therefore
**abolished and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (the test-by-test decisions and bases for
all 40 entries).

**Generator dependency removed**: the generator previously read that JSON and classified
“audit-confirmed genuine support” as “clause gate + Keep”; that branch has been deleted—**clause
citations no longer have an “audit-confirmed” tier** and all fall under “Clause / Pending
verification”.

**Distribution changes** (not one of the repository-wide 2055 `#[test]` entries was changed; the TSV
was regenerated): Keep 746 → 737 (−9: the 9 entries formerly confirmed by the audit as genuinely
supported fell back to pending verification); Pending verification 1045 → 1054; by gate: Clause 811
→ 808, Undecided 496 → 499 (the others remain unchanged: History 313 · Proof 424 · Neither gate
applies 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recalculate and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs only lexical adjudication; the boundaries of what it can determine are stated
accurately:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name lacks these two prefixes, it will be
  misclassified as having “no assertions”—the first batch of 26 (21 retired / 5 kept) and the second
  batch of 18 (11 retired / 7 kept) were each manually reviewed function body by function body.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/char literals and comments can throw the balance off, truncating
  the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once
  truncated to the end of the file, causing the “Assertion Summary” to capture the rest of the file
  and the entry to be classified as “Undecided” rather than “Retirement candidate”. It now masks
  non-code regions (string/char literals, line comments, block comments, and raw strings) before
  balancing the braces; see “Generator Correction” below.
- **Recognition of delegated assertions (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as having “no assertions in the body”. At the time, 4 of the repository’s 15
  “Neither gate applies” entries did in fact contain assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criteria Correction” below.
- **The proof gate is not adjudicated**: every test that passes neither of the first two gates falls
  only under “Undecided” or “Retirement candidate”; the generator never declares that it “should be
  deleted”.
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **All clause citations remain pending verification**: a verifiable section number in the file
  header only means that the test corresponds to an identifiable clause; it does not mean that the
  citation supports the assertion. The machine does not judge whether the citation supports the
  assertion, so even a clause-gate hit stops at “Pending verification” and must be verified by a
  person before the test can be kept.

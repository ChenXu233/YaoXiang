---
title: 'Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement candidate list and retirement records for each batch'
---

# Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **Three Gates (Clause / Incident History / Proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable item-by-item decision
table. The clause-gate sampling audit (40 entries) once measured the proportion of tests that “cited
a clause but could not support the assertion” and thereby **tightened the criteria**; that audit was
repealed and deleted in 0.6-19. **This page and the generator itself are read-only and do not modify
tests**; test retirement is performed in batches (one commit per batch, allowing the whole batch to
be `git revert`ed), with the execution results recorded in each batch-retirement subsection below
and in the commit message.

Outputs:

| Output                              | Purpose                                                                                     |
| ----------------------------------- | ------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (2854 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                                 |

## Criteria

### Scan surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2854** (357 files) |

### Machine criteria for the three gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Meaning of a hit                                         |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause** appears in the first 25 lines of the file header: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are examined together with their parent `mod.rs`                                                                                                                                                                                                                                          | The test can be matched to an identifiable clause        |
| Incident-history gate             | The test function body, function doc comment, or **file header** (`//! 回归背景：issue #226`, for example) names a real failure: `issue #N` / 回归 / 缺陷 / 事故                                                                                                                                                                                                                                                                                                                   | The test pins down an incident that actually occurred    |
| Proof gate                        | **The machine cannot decide this** (“If it were replaced with another correct alternative implementation, would it turn red?” requires human judgment). Therefore, every test that passes neither of the first two gates is classified as “Pending judgment”, never automatically as “Neither”; the only exception is a test with **not a single assertion in its body** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only report “Pending judgment” or “No assertions” |

Rationale for tightening: The 0.6-9 clause gate only required the strings `§`/`RFC`/`SPEC` to appear
in the file header, so 2403 entries were classified as “Keep”. A 40-entry stratified sample measured
in 0.6-10 showed that **half of the citations could not support their assertions** (mis-citation
rate: 50%, 95% interval: 35%–65%)—this measurement was the **direct reason for abandoning the rule
“keep based on a single citation.”** After tightening, only the section-number form is accepted, and
**having a citation still does not mean the citation supports the assertion**—all clause citations
stop at “Pending review”. (This sampling audit was repealed and deleted in 0.6-19: as the
test-retirement pool shrank, 38 entries from the original sample no longer existed, and `--check`
consistently reported “missing 38, extra 38”. The conclusion is retained, but the audit artifacts
are no longer maintained.)

Rationale for the file-header radius: This repository’s convention is to write “回归背景：issue #N”
at the file header rather than repeat it for each test; examining only a test’s own comments would
miss the incident history of the entire file (measured: 7 entries within the test’s own radius, 291
within the file-header radius).

### Categories that are never classified for retirement

The following tests are **always “Keep”** and never enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and operating across a process boundary);
- Tests whose names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline` (current-state
  anchors).

### Disposition semantics

| Disposition          | Meaning                                                                                                                                                                                       |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the incident-history gate is hit, or the proof gate applies (spec-shaped directories / current-state anchor names)                                                            |
| Pending review       | Cites a clause (with a section number, or only an entire RFC without a section number), but the citation has not been manually confirmed—it must be reviewed by a human before it can be kept |
| Retirement candidate | Fails both gates and has only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                                                    |
| Pending judgment     | Fails both gates but has strong assertions; the machine reaches no conclusion                                                                                                                 |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, batch 7e, #593 criteria, L3-1 identity switch, L3-2 display accounting and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                   | Count    |
| ---------------------------------------------------------------------- | -------- |
| Clause (has a verifiable clause)                                       | 1069     |
| Incident history                                                       | 623      |
| Proof (spec-shaped criterion surface / current-state anchor)           | 585      |
| Pending judgment (fails both gates; proof gate awaits manual judgment) | 571      |
| Neither (no assertions in the body)                                    | 6        |
| **Total**                                                              | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1208** | 737 (+471)                        |
| Pending review       | 1350     | 1054 (+296)                       |
| Pending judgment     | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2854** | 2055 (+799)                       |

Keep breakdown: 1208 = proof gate 585 (spec-shaped criterion surface 526 + current-state
anchors 59) + incident-history gate 623. File-level metric: the clause gate covers **129** of the
357 test files.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): Compared with the
pre-4.9.11 baseline table (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
four true hkt criteria, ghost arguments/conflict sets/ignored fields and other P3 criteria), and
none were deleted; renamed entries were recalculated by the same name. There are 2830 rows, with
every key recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2830 rows, matching
the current tree key by key (`--check` exits with 0).

### Two counting changes at the 0.6-19 tightening point

1. **Keep breakdown**: 737 = proof gate 424 (spec-shaped criterion surface 390 + current-state
   anchors 34) + incident-history gate 313. Of the original 2897 entries, the 2121 classified as
   “Keep based on a single citation” are now classified as Pending review (after the sampling audit
   was repealed in 0.6-19, the 9 entries previously classified as “audit-confirmed genuine support”
   were also moved to Pending review—clause citations no longer have an “audit-confirmed” tier).
2. **Incident-history gate 47 → 313**: These are not newly discovered incidents, but a **label
   realignment**—in 0.6-9, entries that hit both the clause and incident-history gates were recorded
   as clause hits. After tightening, a clause hit no longer automatically resulted in “Keep”, so
   these entries had to be caught by the incident-history gate and were therefore folded into that
   count. The total number kept was therefore unaffected (these tests were also classified as “Keep”
   in 0.6-9).

File-level metric at that point: among 285 test files, **136** had a verifiable section number in
their file headers (the old 0.6-9 criterion identified 221).

## Reconciliation between the 0.6-19 point and the 0.6-2 survey

The 0.6-2 survey figures are the first comparison baseline. The reasons for each difference are
listed below:

| Item                                    | 0.6-2 survey                  | Current                                                                                                                                  | Reason for the difference                                                                                                                                                                                                                                                                                   |
| --------------------------------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`               | 3443                          | 2055                                                                                                                                     | Two entries were added after 0.6-2 (check-criterion regression tests for E3005 and E3022), followed by the removal of 21 assertion-free tests from the first batch, 11 weak-assertion tests from the second batch, 2 from the third batch, 1 from the fourth batch, and 1353 from the fifth batch; net −388 |
| Number of test files                    | 296                           | 285                                                                                                                                      | Eleven whole files were retired in the fifth batch                                                                                                                                                                                                                                                          |
| Clause gate                             | 227 files (77%)               | 136 files after tightening; 808 entries                                                                                                  | The criterion was tightened from “the string appears” to “a section number `§<数字>` is present”, nearly halving the file count; the fifth batch retired 902 entries, and the repeal of the sampling audit in 0.6-19 moved another 9 entries from “Keep” to Pending review                                  |
| Incident-history signals                | 442 entries / 148 files       | 313 entries within the gate; three radii: 7 within the test itself / 291 in file headers (38 files) / 1218 across whole files (79 files) | The 148 files in the 0.6-2 survey were broader even than the current whole-file radius of 79 files, with a wider vocabulary and scope; this round strictly uses the four criterion-surface signals                                                                                                          |
| Strong feature-characterization signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                                             | Feature characterization is not one of the three gates; incorporating it into a retirement conclusion would exceed the gate’s authority                                                                                                                                                                     |
| Weak assertions                         | 473 (14%)                     | See the “assertion summary” column in the TSV                                                                                            | The counting units differ: 0.6-2 counted patterns that assert only `is_ok`/`is_some`; this round uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                             |

## 0.6-19 conclusion summary (historical)

1. **The clause gate had previously been significantly overstated**: Under the old criterion, 2403
   entries were classified as “Clause/Keep”. The sample measurement found a 50% mis-citation rate
   (95% interval: 35%–65%)—“citation” and “a citation that supports the assertion” are two different
   things, and the old criterion treated the former as the latter. (This sampling audit was repealed
   and deleted in 0.6-19; the conclusion is retained. See “Repeal of the sampling audit” below for
   the reason for deletion.)
2. **After tightening, approximately 1202 entries genuinely had clause support** (range: 846–1557);
   the rest either need a Pending review ticket or should be judged through the
   incident-history/proof gates.
3. **The retirement surface was unrelated to clause mis-citations**: The 136 candidates had no
   relation to clauses (no assertions/weak assertions). The first batch retired 21 entries, the
   second batch retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15
   criteria correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the
   fifth batch removed 1353 (using the mechanical rule “for the same symbol and result category,
   keep only the strongest entry”), reducing the candidates to 61. The fifth batch’s retirement
   count by gate was: Clause 902 · Pending judgment 428 · Proof 23 · Incident history 0 · Neither
   0—**not a single incident-history-gate entry or zero-assertion entry was removed**.
4. **The incident-history gate was the largest legitimate source of “Keep”** (313 entries): it
   demonstrates that “pinning down an actual incident” is more reliable than “copying a sentence
   from an RFC”.

## First retirement batch (executed, 2026-11-06)

**First batch: of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail**
according to Part Seven of coding-rules: no clause gate, no incident-history gate, and no assertions
in the body). The item-by-item decisions and “same-cell coverage” are given by the 0.6-11a decision
table (21 deleted / 5 kept). Their reasons are not repeated here; only the execution results are
recorded.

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
- **5 kept** (the decision table could not identify replacement coverage, so the hard requirement is
  to keep them): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Second retirement batch (executed, 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were kept** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates fail** according to Part Seven of coding-rules: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—it does not pin down binding power or the parse result).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion
increment”, not “no assertions”—every test selected for deletion names a **unit-level replacement
coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and has stronger
  assertions (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are given in the commit message (task 0.6, second
  test-retirement batch). There are two categories of reason for keeping them: **the proof gate
  applies** (the first three, along with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  sole **unit-level** walkthrough points for their corresponding facts, and no second unit test in
  the repository observes them), and **the incident-history gate applies** (`break_removed` /
  `continue_removed` cite #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Generator correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals—fixed.**

The old implementation located function bodies by balancing braces without distinguishing real code
from braces in string/char literals or comments. Forms such as `tokenize("{")` are common in Rust
source, so the balance was skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “assertion summary”
to capture the remainder of the file (`matchesx11 assertx24 …`) and the entry to be placed in
“Pending judgment” rather than “Retirement candidate”—**the wrong bucket**.

Fix: Add `mask_noncode` to replace the contents of string literals, char literals, line comments,
block comments (including nested ones), and raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`)
with spaces (newlines are preserved, so line and row counts do not change), then balance the braces.
**The mask is used only to find function-body boundaries**; assertion statistics and the
incident-history gate still read the original source, and the criteria themselves were not relaxed.
`--selftest` gained four cases (paired and unpaired braces in ordinary strings, braces in raw
strings and block comments, and braces in char literals), each followed by a sentinel test—the old
implementation obtained the wrong boundary in all four cases, while the new implementation obtains
all four correctly.

### Tests affected by the same bug: 11 entries

Counting method: Compare the **function-body boundaries before and after the fix** test by test,
file by test (the old implementation balanced braces directly, while the new implementation balances
them after masking); entries with different boundaries are affected. Of 3413 tests in the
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

### Bucket differences before and after the fix: 2 entries

Of the other 9 entries, **8 affected only the “assertion summary” column** (their bucket did not
change), while **1 did not even change its summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contained no assertion terms). The eight summary changes are listed individually in the
commit message.

| Test name                   | File                                          | Old bucket                          | New bucket                                  | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and function body contain no `§` section number and no issue/回归/缺陷/事故 ⇒ both the clause gate and incident-history gate fail; the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                     |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending review**                 | The old implementation truncated the body to the end of the file, swallowing text containing “回归 / 缺陷 / 事故” and incorrectly triggering the incident-history gate; the real function body contains no such wording ⇒ the incident-history gate no longer applies; the file header has verifiable clauses (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation was not confirmed by the sampling audit ⇒ Pending review |

The distribution changes accordingly: Clause 1713 → 1714 · Incident history 314 → 313 · Keep 776 →
775 · Pending review 2121 → 2122 · Pending judgment 412 → 411 · Retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changed only the
implementation of the criteria, not the tests.

## Third retirement batch (executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept.** (A single directory cluster = the `middle::passes::codegen` module under
test; criterion = all **three gates fail** according to Part Seven of coding-rules.)

This batch follows the **keep criterion** established by the previous batch: a unit-level
observation point may only be replaced by another **unit test**; corpus/integration tests operate at
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (only the function
    name differs after comments are removed): both use `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the "`execute_module` entry
    path returns non-Void", but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the stated intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` is identical in shape to the inline `Symbol` in this
    entry). “A name that was never inserted cannot be found” and “a name cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walk each `scope.get(name)` layer,
    returning `None` if not found) ⇒ this entry has zero increment. Replacement coverage =
    `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that
    “executes directly without serialization” (the serialization variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point for the
    rejection branch where `OperandResolver::to_reg` has `id > 255` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no second test in the repository
    makes `to_reg` go out of range). `is_err()` is a discriminating assertion (removing the guard
    would turn the test red), not merely a check that it did not panic.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

### A census blind spot found in this batch (**fixed in 0.6-15**, see “Generator criteria correction” below)

The census’s recognition of “delegated assertions”, `\b(assert|check)[A-Za-z_]*\s*\(`, could not
match helpers with digits in their names: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion— and 2 of the 5 candidates in this
batch were consequently misclassified as “no assertions in the body”.

After all 15 repository-wide “Neither” entries were reviewed individually (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form): **4 did in fact contain
assertions**—3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The other 11 genuinely contained no
assertions.

**Removing those 4 directly under the machine’s “Neither” classification would have wrongly deleted
tests with criteria**—the item-by-item human judgment in this batch prevented their deletion; the
generator-side fix is described under “Generator criteria correction (0.6-15)” below.

## Generator criteria correction (0.6-15)

**Two criteria blind spots were fixed: digits in helper names and the `match` + `panic!` form.**
This round **does not delete any test** (the repository-wide `#[test]` count remains 3411); it only
changes how the generator recognizes whether a test body contains assertions.

### What was fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as “having no assertions in the body”.
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in one arm, so the `assert!` macro is not lexically visible (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: scan the
   expression from the `match` keyword to the first `{`, determine the block boundary by **balancing
   braces**, and count it only if `panic!(` appears within the block. **The decision is made on
   masked lines**— braces in strings and comments do not participate in balancing, and `panic!` in a
   comment is not treated as an assertion.

### Bucket differences: 3 entries (the gate and disposition changed)

| Test name                                           | File                                           | Old bucket                     | New bucket                          | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------ | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                   |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization-round-trip entry)                                                                                                                                                                                                         |

Another **77 entries changed only the “assertion summary” column** (their gate and disposition did
not change): most gained `match_panicxN` in the summary (their bodies contain the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “Neither” tier**: this tier is the machine’s **confident verdict**
(not a single assertion in the body), and its criterion is a hard requirement; “Retirement
candidate” is only a pool awaiting manual review, and the size of that pool is not a verdict.
Result: Gate Neither 14 → 11 · Pending judgment 923 → 926; Disposition Retirement candidate 103 →
100 · Pending judgment 411 → 414.

### Existing 11 “Neither” entries: individual review conclusions

After all 11 repository-wide “Neither” entries were read against the original source, **all 11
genuinely contained no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form,
and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, merely ensuring that it does not crash                               | Genuinely no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains a `context()` handle and discards it                                                    | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts and discards them               | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (within the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were kept in the
0.6-11a decision table because **replacement coverage could not be identified**; the conclusions of
this review agree with that table.

### Reverse spot-check: was the relaxation excessive?

Five entries were sampled with the fixed seed (20261107) from the 88 newly recognized assertion
entries, and their original source was read to confirm that they really assert:

| Spot-check entry                                            | File                                                 | Assertion in the source                                                                                                                          |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching `match` arm; `panic!("Expected AssocType")` if it does not match                                          |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                      |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` comparing the constraint type in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                              |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                            |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validating the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert a concrete value or variant (they would turn red if the implementation were replaced
with another correct path)—**the relaxation was not excessive**. Reverse controls were also added to
`--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither may be
recognized as an assertion.

### The criteria have teeth (developmental proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), all the new `--selftest` cases **turned red**, with exit code 1; the
new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the whole state.

## Fourth retirement batch (executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend’s test directory), 1 was retired and 9 were
kept** (a single directory cluster, with three files read together before deciding:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **three gates** in Part Seven of coding-rules; keep criterion = “a
unit-level observation point may only be replaced by another unit test, while corpus/integration
tests operate at the process-boundary layer”; **deletion requires naming a concrete replacement
coverage test; if no replacement can be identified or the test cannot be understood, it is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step before
  obtaining `capture_stack`), and its assertions are **strictly stronger**: it asserts that the
  stack is nonempty and that `stack[0].function_name == "main"` (pinning down the top-of-stack
  position), whereas the listed entry only asserts `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each original source,
  each is the **sole unit-level observation point** for some property (the two distinct
  magic-number/version branches in load, the YXBC routing layer, the Some/None sides of Weak,
  stepping with no frames, `step_out` popping the stack, and running to completion leaving the stack
  empty), and no unit test capable of replacing it could be identified ⇒ keep under the hard
  requirement. The basis for each entry is given in the commit message (the decision table is not
  included in this page).
- **Figures**: Repository-wide `#[test]` 3409 → 3408; the single deletion = `git diff` counts
  `-#[test]` on 1 line and `+#[test]` on 0 lines; the dominant test
  `test_capture_stack_during_execution` passes on its own. Census: Retirement candidate 99 → 98 ·
  Pending judgment 925 → 924 · Clause 1713 · Incident history 313 · Proof 447 · Neither 11 · Pending
  review 2121 · Keep 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Fifth retirement batch (executed, 2026-11-07)

**Fifth batch: 1353 unit tests were retired in bulk using the mechanical rule “for the same symbol
and result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single entry in the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without an individual argument for every entry)**: For the same
  symbol under test + the same assertion-result category, keep only the entry with the strongest
  assertion and delete the others.
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper in the same file); when multiple symbols are reached, classify by
    the **primary symbol** (the first repository call). Symbols are qualified by repository path and
    are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong, keep the
    first one in the file.
  - If a test asserts multiple categories (making the primary category indeterminate), **keep it**
    rather than guess.
- **Three exceptions (not one entry was removed)**: ① names or comments cite `issue #`
  / 回归 / 缺陷 / 事故 (the incident-history gate); ② a symbol has only one test (deleting it would
  leave the symbol without a unit-level observation point); ③ a `#[should_panic]` test is the
  symbol’s only should_panic case. The 313 incident-history-gate entries and the 11 “Neither”
  entries had **zero** retirements.
- **Figures**: Repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  on 1353 lines and `+#[test]` on 0 lines. Census by gate (current values after the 0.6-19 repeal of
  the sampling audit): Clause 808 · Incident history 313 · Proof 424 · Pending judgment 499 ·
  Neither 11. Census by disposition (current values): Keep 737 · Pending review 1054 · Pending
  judgment 203 · Retirement candidate 61. The retirement count for this batch by gate was: Clause
  902 · Pending judgment 428 · Proof 23 (0.6-19 reclassified the 9 “audit-confirmed genuine support”
  entries as Pending review, so the current gate/disposition values differ from those at the close
  of the fifth batch).
- **Cleanup accompanying the deletions**: Helper functions used exclusively by deleted tests,
  imports that became unused, and struct fields that became obsolete were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two out-of-scope deletions that must be recorded**: There were 29 entries that the census
  originally classified as “Keep” but that this batch’s rule still deleted—23 current-state anchors
  (names containing unchanged/anchor/guard/preserve/baseline, many of which were false matches on
  **domain terms** such as “guard” or “preserves”, e.g. `test_while_guard_scope_balanced`) and 6
  entries with clause support confirmed by the audit. This batch followed the closed three-exception
  list defined by the criterion surface and did not add protection for these two categories; to
  restore them, fill them back according to the Keep/Delete comparison table in this page.
- **Failure and repeal of the sampling audit**: The 40-entry sample was drawn from the test pool
  with a fixed seed. After the fifth batch’s retirements, 38 entries from the original sample no
  longer existed, so the audit’s `--check` consistently reported “missing 38, extra 38”. This
  sampling audit was repealed and deleted in 0.6-19 (the script, data file, and the generator’s
  dependency on it were all removed); see “Repeal of the sampling audit” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Sixth retirement batch (executed, 2026-11-26)

**Sixth batch: mechanism rollback from the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while another 4 prohibition criteria had never entered the repository.**
This batch does not use the three gates to decide whether the tests “should be kept”; instead, the
mechanisms under test were **rolled back as a whole**: the criteria written in the first six rounds
of 4.9.9 for downstream ambiguity mechanisms (candidate-provider priority / candidate-signature
comparison / owner-compatibility reasoning / named-argument fallback on the IR side / the
import-name resolution-point E5006 prohibition) were retired along with the mechanisms
themselves—with no mechanism, the tests have no subject under test. These deletions are registered
as a “batch” under coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds plus 1 alias-import named-argument criterion). The 2 retained
    entries pin down the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired—the
    file only existed in an intermediate 4.9.9 commit and appeared in neither the parent commit nor
    that version’s baseline table; after the prohibition was withdrawn, there was no subject under
    test, so this batch did not reduce the baseline table’s row count.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture’s
    behavior no longer holds); the same-named corpus-difference baseline entry was deleted in the
    same batch. Baseline accounting is stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 rows** (the intermediate state had contained the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate**: The 2 retained entries = **incident-history gate** (they pin the real defect
  registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time parameter
  name, leaving `E1014 available` empty); most of the 28 retired entries had originally been
  incident-history-gate criteria, but the reason for this batch’s deletion is **not** the three
  gates (it is not a judgment that they were worthless)—the mechanism under test was rolled back.
- **Replacement coverage**: Cross-unit named arguments from bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Recovery**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable in the public syntax and is a
  defensive guard, whose unit test merely prevents accidental deletion).
- **Figures** (after this batch was regenerated): Repository-wide `#[test]`: 2680 entries / 334
  files; the previous baseline table had 2688 entries → the current tree has 2680 entries (−8); the
  current tree has 1 entry absent from the old table, the old table has 9 entries absent from the
  current tree, and 0 same-key rows had their content recomputed.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the whole batch.

## Repeal of the sampling audit (0.6-19)

**Criterion**: The sampling audit (0.6-10) measured the “true support rate” of clause citations, but
after 0.6-18 the retention rule no longer looks at citations (it changed to “for the same symbol and
result category, keep only the strongest entry”, reducing the test pool from 3408 to 2055). Of the
original 40-entry sample, 38 entries no longer existed, so the audit’s `--check` consistently
reported “missing 38, extra 38”—keeping it would only produce continuous alarms. Therefore, it was
**repealed and deleted**.

**What was deleted**: The sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (the 40 item-by-item decisions and their
bases).

**The generator’s dependency was removed at the same time**: The generator previously read that JSON
and classified “audit-confirmed genuine support” as “Clause gate + Keep”; that branch was
deleted—**clause citations no longer have an “audit-confirmed” tier** and are always classified as
“Clause / Pending review”.

**Distribution changes** (not one of the repository-wide 2055 `#[test]` entries was changed, and the
TSV was regenerated): Keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as
genuinely supported moved back to Pending review); Pending review 1045 → 1054; by gate: Clause 811 →
808, Pending judgment 496 → 499 (the others are unchanged: Incident history 313 · Proof 424 ·
Neither 11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the whole batch.

## Rerun and self-check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (byte-for-byte identical across two runs)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical decisions, and its boundaries are stated honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “no assertions”—the first batch’s 26 entries (21 retired / 5 kept) and the second
  batch’s 18 entries (11 retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: When the generator locates a function body, it
  balances braces; braces in string/char literals and comments can skew the balance, truncating the
  function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated
  to the end of the file, causing the “assertion summary” to capture the remainder of the file and
  the entry to be placed in “Pending judgment” rather than “Retirement candidate”. The generator now
  masks non-code regions (strings / char literals / line comments / block comments / raw strings)
  before balancing them; see “Generator correction” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing them were
  misclassified as “having no assertions in the body”. At the time, 4 of the repository’s 15
  “Neither” entries were measured as actually containing assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion is now relaxed to `[A-Za-z0-9_]*`, and `match` + `panic!`
  recognition has been added; see “Generator criteria correction” below.
- **The proof gate is not adjudicated**: Every test that “fails both gates” is classified only as
  “Pending judgment” or “Retirement candidate”; the generator never announces that it “should be
  deleted”.
- **No cross-file deduplication**: Fully duplicated tests are not identified in this table (0.6-2
  measured them at only 1%, which does not constitute a retirement surface).
- **Clause citations are always pending review**: A verifiable section number in the file header
  only means that the test “can be matched to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so a clause hit still
  stops at “Pending review” and must be manually verified before the test can be kept.

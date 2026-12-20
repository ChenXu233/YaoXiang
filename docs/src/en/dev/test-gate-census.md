---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Preparatory material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **Three Gates (clause / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a repeatable, item-by-item decision
table. The clause gate’s sampling audit of 40 entries measured the proportion of cases that “cited a
clause but could not support the assertion” and therefore **tightened the criteria**; that audit was
deprecated and deleted in 0.6-19. **Neither this page nor the generator modifies tests**; test
retirement is performed in batches, with one commit per batch that can be reverted as a whole with
`git revert`. Execution results are recorded in the batch-retirement subsections below and in the
commit messages.

Artifacts:

| Artifact                            | Purpose                                                                                      |
| ----------------------------------- | -------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (3629 lines plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, with `--check` and `--selftest`)                                      |

## Scope and Definitions

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **3629** (403 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                      | Meaning of a hit                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable item** appears in the first 25 lines of the file header: a section-number form such as `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are evaluated together with their parent `mod.rs`                                                                                                                                                                             | The test maps to a specific, nameable clause               |
| Incident-history gate             | The test function body, function documentation comment, or **file header** (such as `//! Regression context: issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                            | The test pins down an incident that has actually occurred  |
| Proof gate                        | **The machine cannot decide this** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails the first two gates is classified as “pending judgment,” not automatically as “none pass”; the only exception is a body with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending judgment” or “no assertions” can be assigned |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain
`§`/`RFC`/`SPEC`**, resulting in 2403 entries being classified as “keep.” The stratified sample of
40 entries in 0.6-10 found that **half of the citations could not support the assertions** (50%
miscitation rate, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning
“keep based on a single citation.”** After tightening, only section-number forms are accepted, and
**having a citation still does not mean the citation supports the assertion**—all clause citations
are therefore classified only as “pending verification.” (This sampling audit was deprecated and
deleted in 0.6-19: as the test pool shrank through retirement, 38 entries from the original sample
no longer existed, so `--check` always reported “38 missing, 38 extra”; the conclusion is retained,
but the audit artifact is no longer maintained.)

Rationale for the file-header radius: this repository conventionally records “Regression context:
issue #N” in the file header rather than repeating it in each test comment. Looking only at each
test’s own comments would miss the incident history of the entire file (measured: 7 entries at the
test’s own radius versus 291 at the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “keep”** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and cross a process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Meaning of Dispositions

| Disposition          | Meaning                                                                                                                                                                               |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the incident-history gate is hit, or the proof gate applies (a spec-shaped directory / current-state anchor name)                                                     |
| Pending verification | A clause is cited (with a section number, or only an entire RFC without one), but the citation has not been manually confirmed—it must be verified before the test can be kept        |
| Retirement candidate | The first two gates both fail and the assertion surface consists only of weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review |
| Pending judgment     | The first two gates both fail, but there are strong assertions; the machine reaches no conclusion                                                                                     |

## Distribution (Current TSV)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                                          | Count    |
| --------------------------------------------------------------------------------------------- | -------- |
| Clause (has a verifiable item)                                                                | 1365     |
| Incident history                                                                              | 672      |
| Proof (spec-shaped criterion surface / current-state anchor)                                  | 864      |
| Pending judgment (neither of the first two gates passes; the proof gate awaits manual review) | 722      |
| None pass (no assertions in the body)                                                         | 6        |
| **Total**                                                                                     | **3629** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1536** | 737 (+799)                        |
| Pending verification | 1717     | 1054 (+663)                       |
| Pending judgment     | 301      | 203 (+98)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3629** | 2055 (+1574)                      |

Structure of the keeps: 1536 = 864 proof-gate entries (775 spec-shaped criterion surfaces + 89
current-state anchors) + 672 incident-history entries. File-level tally: among 403 test files, the
**clause gate** covers **159**.

A full regeneration currently produces 3629 rows across 403 test files. The per-key records are in
the TSV, and `--check` validates that this page matches the current tree.

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Keep structure**: 737 = 424 proof-gate entries (390 spec-shaped criterion surfaces + 34
   current-state anchors) + 313 incident-history entries. Of the original 2897 entries, the 2121
   that were “kept based on a single citation” are now classified as pending verification. After the
   0.6-19 sampling audit was deprecated, the 9 entries previously classified as “audit-confirmed
   genuine support” also became pending verification—clause citations no longer have an
   “audit-confirmed” tier.
2. **Incident-history gate 47 → 313**: these are not new incidents; this is **label realignment**.
   In 0.6-9, an entry that hit both the clause and incident-history gates was recorded under the
   clause gate. After tightening, a clause hit no longer automatically meant “keep,” so these
   entries had to be caught by the incident-history gate, and their counts were merged into that
   gate. The total number of keeps is therefore unaffected (these tests were also kept in 0.6-9).

The file-level tally at the time was 285 test files, of which **136** had a verifiable section
number in the file header (the old 0.6-9 criterion covered 221 files).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. Each difference is attributed
below:

| Item                            | 0.6-2 survey                  | This run                                                                                                                                     | Reason for the difference                                                                                                                                                                                                                                                                     |
| ------------------------------- | ----------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                                                         | After 0.6-2, 2 were added (regression tests for the check criteria of E3005 and E3022); then 21 no-assertion tests were deleted under the first list, 11 weak-assertion tests under the second list, 2 under the third list, 1 under the fourth list, and 1353 under the fifth list; net −388 |
| Number of test files            | 296                           | 285                                                                                                                                          | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                       |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 by item                                                                                                      | The criterion was tightened from “the token appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and after the 0.6-19 sampling audit was deprecated, another 9 moved from “keep” to pending verification                |
| Incident signals                | 442 entries / 148 files       | 313 within the gate; three radii: 7 at the test’s own radius / 291 at the file-header radius (38 files) / 1218 across whole files (79 files) | The 0.6-2 figure of 148 files is broader even than the 79 files at this run’s whole-file radius; its vocabulary and scope are larger. This run strictly follows the four signals specified by the criteria card                                                                               |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                                                 | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gate’s authority                                                                                                                                                                      |
| Weak assertions                 | 473 (14%)                     | See the TSV’s “assertion summary” column                                                                                                     | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; this run uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                               |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2403
   entries were classified as “clause/keep.” The sampling audit measured a 50% miscitation rate (95%
   interval 35%–65%)—a “citation” and a “citation that supports the assertion” are different things,
   and the old criteria treated the former as the latter. (This sampling audit was deprecated and
   deleted in 0.6-19; the conclusion is retained, and the reason for deletion appears in
   “Deprecation of the Sampling Audit” below.)
2. **After tightening, approximately 1202 entries genuinely have clause support** (range 846–1557).
   The rest either await verification or should be classified through the incident-history/proof
   gates in the first place.
3. **The retirement surface is unrelated to clause miscitation**: the 136 candidates had no clause
   (no assertions/weak assertions). The first batch retired 21, the second retired 11, the generator
   correction added 1, the third batch removed 2, the 0.6-15 criteria correction removed 3, the
   redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed 1353 under the
   mechanical rule “for the same symbol and result category, keep only the strongest entry,”
   reducing the candidate count to 61. The fifth batch’s retirement count by gate was: clause 902 ·
   pending judgment 428 · proof 23 · incident history 0 · none pass 0—**not one entry from the
   incident-history gate or the zero-assertion line was removed**.
4. **The incident-history gate is the largest legitimate source of keeps** (313 entries): it
   demonstrates that “pinning down a real incident” is more reliable than “copying a sentence from
   an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**Batch 1: Of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **Three Gates** in Part Seven
of coding-rules fail: no clause gate, no incident-history gate, and no assertions in the body). The
item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21
deleted / 5 kept). This page does not repeat the reasons; it records only the execution result.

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
- **5 kept** (the decision table could not identify replacement coverage, so the hard requirement is
  to keep them): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed, 2026-11-06)

**Batch 2: Of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 were kept** (a single directory cluster—the pratt prefix-parsing module;
criterion = all **Three Gates** in Part Seven of coding-rules fail: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—it does not pin binding power or the parse result).

The difference between this batch and the first must be made explicit: these tests **contain
assertions** and are not empty tests. The reason for retirement is “all Three Gates fail + zero
criterion increment,” not “no assertions.” Every test classified for deletion names a **unit-level
replacement coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for each entry follows **the same** `parse_expression → parse_prefix → prefix_info` path
  and makes a stronger assertion (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, and `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are in the commit message (task 0.6, second
  test-retirement batch). There are two classes of reason for keeping them: the **proof gate
  applies** (the first three, along with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  only **unit-level** observation points for their respective facts, and the repository contains no
  second unit test that observes them), or the **incident-history gate applies** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncates a function body when it encounters braces inside literals — fixed.**

The old implementation obtained the function body by balancing braces without distinguishing real
code from braces in string/character literals or comments. Such forms as `tokenize("{")` are common
in Rust source, so the balance was skewed and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “assertion summary”
to capture the remainder of the file (`matchesx11 assertx24 …`) and the entry to be bucketed as
“pending judgment” rather than “retirement candidate”—**a misclassification**.

Fix: add `mask_noncode` to replace the contents of string literals, character literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces first (newlines are preserved, as are line numbers and line counts), and only
then balance the braces. **The mask is used solely to find function-body boundaries**; assertion
statistics and the incident-history gate still read the original text, and the criteria themselves
have not been relaxed. `--selftest` now has 4 cases (paired and unpaired braces in ordinary strings,
braces in raw strings and block comments, and braces in character literals), each followed by a
sentinel test—the old implementation got all four boundaries wrong, while the new implementation
gets all four right.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (the old implementation balanced literal braces, whereas the new implementation
balances braces after masking); any entry whose boundaries differ is affected. Of all 3413 tests in
the repository, the old implementation got the boundaries wrong for **11**:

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

### Bucket Changes Before and After the Fix: 2

Of the other 9 entries, **8 affected only the “assertion summary” column** (the bucket did not
change), and **1 did not change even the summary** (`test_fstring_close_brace_escape_preserved_raw`:
the old implementation omitted the closing `}` line, and that line contains no assertion keyword).
The eight summary changes are listed individually in the commit message.

| Test name                   | File                                          | Old bucket                          | New bucket                                  | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the function body contains a § section number or issue/regression/defect/incident ⇒ the clause and incident-history gates both fail; the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                                      |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file, swallowed text containing “regression / defect / incident,” and incorrectly classified it as an incident-history gate hit; the real function body contains no such wording ⇒ the incident-history gate no longer applies. The file header contains verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but the citation was not confirmed by the sampling audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed, 2026-11-07)

**Batch 3: Of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 were kept after item-by-item review.** (A single directory cluster—the
`middle::passes::codegen` module under test; criterion = all **Three Gates** in Part Seven of
coding-rules fail.)

This batch follows the **keep criterion** established by the previous batch: a unit-level
observation point may only be replaced by another **unit test**; corpus/integration tests are at the
process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both use `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its documentation comment claims to verify that “the
    `execute_module` entry path returns non-Void,” but the body never observes the return value of
    `execute_module` (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not
    implemented, and the body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    a positive lookup (`lookup("a").is_some()`), a negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this entry).
    Looking up a name that was never inserted and looking it up after it has been popped follow the
    same path in `SymbolScopeManager::lookup` (walk the layers through `scope.get(name)`, returning
    `None` when it is not found) ⇒ this entry contributes zero increment. Replacement coverage =
    `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that
    “executes directly without serialization” (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no second test anywhere in the
    repository causes `to_reg` to go out of range). `is_err()` is a discriminating assertion
    (removing the guard would make it fail), not merely a check that it “did not panic.”
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

### A Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criteria Correction” below)

The census’s recognition of “delegated assertions” uses `\b(assert|check)[A-Za-z_]*\s*\(` and
**cannot match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call
such as `assert_slot_is_42(&interp)` is not recognized as an assertion— and 2 of the 5 candidates in
this batch were consequently misbucketed as “no assertions anywhere in the body.”

After reviewing all 15 “none pass” entries individually (broadening helper names to allow digits and
additionally recognizing the `match` + `panic!` form), **4 actually had assertions**—3 used the
numeric helper above (`assert_slot_is_42`), and 1 was `test_weak_from_arc` under
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does in fact assert). The other 11 truly contained no
assertions at all.

**Directly removing these 4 based on the machine’s “none pass” result would wrongly delete tests
with criteria**. The item-by-item human review in this batch prevented that; the corresponding
generator-side fix appears in “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots were fixed: helper names containing digits and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411) and
changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **The name portion of delegated assertions now allows digits**: `\b(assert|check)[A-Za-z_]*\s*\(`
   → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could not match helper names such as
   `assert_slot_is_42(&interp)`, so a test containing such a call was treated as having “no
   assertions in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is
   written in one of the arms, so the `assert!` macro is not visible lexically (test-specification
   rule 6.1 requires `assert!(matches!(...))`, but existing code has this form). Recognition works
   by scanning the expression from the `match` keyword to the first `{`, determining the block
   boundary through **brace balancing**, and accepting it only if `panic!(` appears in the block.
   **The decision is made on masked lines**— braces in strings and comments do not participate in
   balancing, and `panic!` in a comment is not treated as an assertion.

### Bucket Changes: 3 (Gate and Disposition Changed)

| Test name                                           | File                                           | Old bucket                       | New bucket                          | Basis                                                                                                                                                                                                                                                    |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------- | ----------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | None pass / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was previously unrecognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | None pass / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and the old pattern missed it; it is now recognized as an assertion                                                                                          |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | None pass / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization-roundtrip entry)                                                                                                                                                                                                        |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition did not
change): most summaries gained `match_panicxN` because the body contains a `match` + `panic!` form,
and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3; `src/package/tests/cache.rs`:
1—helper names containing digits).

**The relaxation changes only the “none pass” tier**: that tier is the machine’s **high-confidence
verdict** (not a single assertion in the body), and its criterion is a hard requirement; a
“retirement candidate” is merely a pool awaiting manual review, so its size is not a verdict. All
other buckets, including the weak-assertion pool, retain their original criteria. The result:
gates—none pass 14 → 11 · pending judgment 923 → 926; dispositions—retirement candidate 103 → 100 ·
pending judgment 411 → 414.

### Existing 11 “None Pass” Cases: Item-by-Item Review Conclusions

After individually reading all 11 repository-wide “none pass” entries, **all 11 truly contain no
assertions at all** (including no `assert*` / `check*` helpers, no `match` + `panic!` form, and no
`#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, guaranteeing only that it does not crash                             | Truly no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer`s, obtains their contexts, and discards them                       | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Truly no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (within the wasm32 cfg gate)                            | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the four entries in reducer.rs) were classified as
“keep” in the 0.6-11a decision table because **replacement coverage could not be identified**; this
review reaches the same conclusion.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were read from the 88 entries “newly recognized as assertions,” using a fixed seed
(20261107), to confirm that they genuinely assert:

| Spot-checked entry                                          | File                                                 | Assertion in the source                                                                                                                                              |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | The matching `match` arm contains two `assert_eq!` calls; if it does not match, it executes `panic!("Expected AssocType")`                                           |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | The matching arm contains `assert!(msg.contains("src/evil.yx"))`; if it does not match, it executes `panic!("expected InvalidPackage, got …")`                       |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | The matching arm compares constraint types with `assert_eq!`; if it does not match, it executes `panic!("不是 Dynamic 变体…")`                                       |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | The matching arm contains `assert!(!delta.edits.is_empty())`; if it does not match, it executes `panic!("Expected TokensDelta variant")`                             |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | The matching arm contains three `assert_eq!` / `assert!` calls that verify the error code and message; if it does not match, it executes `panic!("不是 Disproved…")` |

All 5 assert a concrete value or concrete variant (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: neither a `match` without `panic!` nor `panic!` appearing only in a comment
may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator is reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **turn red** and the exit
code is 1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit, and `git revert <sha>` restores them as a
whole.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Batch 4: Of the 10 “retirement candidates” in the directory cluster `src/backends/interpreter/`
(the interpreter backend’s test directory), 1 was retired and 9 were kept** (a single directory
cluster; all three files were read before making a judgment: `tests/bytecode_load.rs`: 4 entries ·
`tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4 entries). Criterion = the **Three Gates**
in Part Seven of coding-rules; keep criterion = “a unit-level observation point may only be replaced
by another unit test; corpus/integration tests are at the process-boundary layer”; **deletion
requires naming a concrete replacement coverage test; if no replacement can be identified or
understood, the entry is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, plus one step before
  obtaining `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack
  is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position),
  whereas the listed entry only asserts `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source, they are
  each the **only unit-level observation point** for a particular property (the two load
  magic/version branches differ, the YXBC routing layer, the Weak Some/None sides, stepping with no
  frames, `step_out` popping the stack, and running to completion with an empty stack). No unit test
  capable of replacing them could be identified ⇒ keep as required by the hard rule. The reasons for
  each entry are in the commit message (the decision table is not included in this page).
- **Numbers**: repository-wide `#[test]` 3409 → 3408; 1 deleted = `git diff` counted `-#[test]` on 1
  line and `+#[test]` on 0 lines; the dominant test `test_capture_stack_during_execution` passes
  when run on its own. Census: retirement candidate 99 → 98 · pending judgment 925 → 924 · clause
  1713 · incident history 313 · proof 447 · none pass 11 · pending verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Batch 5: 1353 unit tests were retired in bulk under the mechanical rule “for the same symbol and
result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single E2E test under `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without an individual argument for each entry)**: for the same
  symbol under test and the same assertion-result category, keep only the entry with the strongest
  assertion and delete the rest.
  - Symbol under test = a repository symbol called in the test body (including calls passed through
    one layer of a helper in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by their repository path
    and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (an E code) / a specific variant
    match / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strength is equal within a group, keep
    the first entry in the file.
  - When a test asserts multiple categories at once (making the primary category indeterminate),
    **keep it**; do not guess.
- **Three exceptions (not one entry was removed)**: ① the name or comment names `issue #` /
  regression / defect / incident (the incident-history gate); ② a symbol has only one test (deleting
  it would leave the symbol without a unit-level observation point); ③ an `#[should_panic]` test is
  the symbol’s only should_panic case. The incident-history gate’s 313 entries and the 11 “none
  pass” entries had **0 retirements**.
- **Numbers**: repository-wide `#[test]` 3408 → 2055; 1353 deleted = `git diff` counted `-#[test]`
  on 1353 lines and `+#[test]` on 0 lines. Census (by gate, current values after the 0.6-19 sampling
  audit was deprecated): clause 808 · incident history 313 · proof 424 · pending judgment 499 · none
  pass 11. Census (by disposition, current values): keep 737 · pending verification 1054 · pending
  judgment 203 · retirement candidate 61. The batch’s retirement count by gate was: clause 902 ·
  pending judgment 428 · proof 23 (after 0.6-19 reclassified the 9 entries formerly “audit-confirmed
  genuine support” as pending verification, the current gate/disposition values differ from those at
  the time the fifth batch was closed).
- **Cleanup alongside deletion**: helper functions used only by deleted tests, along with imports
  and struct fields made invalid by the deletions, were removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two kinds of overreach that must be recorded**: 29 entries originally classified as “keep” were
  still deleted by this batch’s rule—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were **domain-word** false positives such
  as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries with
  audit-confirmed genuine clause support. This batch followed the closed list of three exceptions on
  the criteria card and did not provide additional protection for these two categories; restoring
  them only requires refilling the keep/delete comparison table on this page.
- **Failure and deprecation of the sampling audit**: the 40-entry sample was drawn from the test
  pool using a fixed seed, and after the fifth batch’s retirements, 38 entries in the original
  sample no longer existed. The audit’s `--check` therefore always reported “38 missing, 38 extra.”
  This sampling audit was deprecated and deleted in 0.6-19 (the script, data file, and the
  generator’s dependency on it were removed together); see “Deprecation of the Sampling Audit”
  below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Batch 6: The mechanism rollback in the 4.9.9 narrowing round retired 28 tests deleted along with
their mechanism, while another 4 prohibition-criterion tests had never been committed.** This batch
does not use the Three Gates to decide whether tests should remain; instead, the mechanism under
test was **rolled back as a whole**. The criteria written for the downstream ambiguity mechanisms in
the first six rounds of 4.9.9 (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / the E5006 prohibition at the
imported-name resolution point) were retired along with the mechanism itself—with the mechanism
gone, the tests had no object under test. These deletions are registered as a “batch” under
coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds and 1 alias-import named-argument criterion). The 2 retained
    entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition-criterion tests were
    retired with the file—the file existed only in an intermediate 4.9.9 commit, and neither the
    parent commit nor that version’s checked-in manifest included it; once the prohibition was
    withdrawn, there was no object under test, so this batch does not decrement the checked-in
    manifest.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture’s
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline is stated separately: **relative to direct parent commit `ac810e97`,
    405 → 404 rows** (the intermediate state had included the fixture); **relative to the pre-4.9.9
    baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained entries = **the incident-history gate** (they pin the real
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-phase
  parameter name, leaving `E1014 available` empty). Most of the 28 retired entries had originally
  fallen under the incident-history gate, but the reason for this batch’s deletion **is not** the
  Three Gates (it is not a judgment that they were worthless); it is the rollback of the mechanism
  under test.
- **Replacement coverage**: cross-unit named arguments through a bare-name import = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (driver: 10 + integration: 5) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` under
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable in the public syntax and is a defensive
  guard that the unit test protects against accidental deletion).
- **Numbers** (after this batch was regenerated): repository-wide `#[test]`: 2680 entries / 334
  files; the previous checked-in manifest had 2688 entries → the current tree has 2680 (−8); 1 entry
  exists in the current tree but not in the old table, 9 entries exist in the old table but not in
  the current tree, and 0 same-key rows changed after recalculation.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), and `git revert <sha>` rolls it back as a whole.

## Deprecation of the Sampling Audit (0.6-19)

**Criterion**: the sampling audit (0.6-10) measured the “true support rate” of clause citations, but
after 0.6-18 the keep rule no longer examines citations (it became “for the same symbol and result
category, keep only the strongest entry,” reducing the test pool from 3408 to 2055). Of the original
40 sample entries, 38 no longer exist, so the audit’s `--check` always reports “38 missing, 38
extra”—keeping it would only produce a continuing alarm. It was therefore **deprecated and
deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (the 40 item-by-item decisions and their
bases).

**The generator’s dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause citations no longer have an “audit-confirmed” tier** and are always classified as
“clause / pending verification.”

**Distribution changes** (not one of the repository-wide 2055 `#[test]` entries was changed, and the
TSV was regenerated): keep 746 → 737 (−9: the 9 entries formerly confirmed by the audit as genuine
support returned to pending verification); pending verification 1045 → 1054; by gate: clause 811 →
808, pending judgment 496 → 499 (the others remain unchanged: incident history 313 · proof 424 ·
none pass 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), and `git revert <sha>` rolls it back as a whole.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # Before CI/commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical determination only, and its boundaries are stated truthfully:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it is
  misclassified as “no assertions”—the first batch’s 26 entries (21 retired / 5 kept) and the second
  batch’s 18 entries (11 retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/character literals and comments can skew the balance and
  truncate the body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once
  truncated to the end of the file, causing the “assertion summary” to capture the remainder of the
  file and the entry to be bucketed as “pending judgment” rather than “retirement candidate.” The
  generator now masks non-code regions (strings / character literals / line comments / block
  comments / raw strings) before balancing them; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not include digits in its `[A-Za-z_]*` portion, so calls
  such as `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such
  calls were misclassified as having “no assertions in the body.” At the time, 4 of the repository’s
  15 “none pass” entries actually had assertions (3 numeric helpers + 1 in the `match` + `panic!`
  form). The name portion has now been broadened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criteria Correction” below.
- **The proof gate is not adjudicated**: any test that “fails both first gates” is classified only
  as “pending judgment” or “retirement candidate”; the generator never declares that it “should be
  deleted.”
- **No cross-file deduplication**: exactly duplicate tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations are always pending verification**: a verifiable section number in the file
  header only shows that the test “maps to a specific, nameable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether the citation supports the
  assertion, so even a clause-gate hit is classified only as “pending verification” and must be
  manually verified before it can be kept.

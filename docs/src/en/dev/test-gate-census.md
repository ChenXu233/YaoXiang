---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Great Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Great Cleanup)

Prerequisite material for WBS 0.6, the “Great Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable item-by-item decision
table. A sampled audit of the clause gate (40 items) once measured the proportion of tests that
“cited a clause but could not support the assertion” and consequently **tightened the criteria**;
that audit was repealed and deleted in 0.6-19. **This page and the generator itself only read tests
and do not modify them**; test retirement is performed in batches (one commit per batch, with the
entire batch reversible via `git revert`), and execution results are recorded in the per-batch
retirement subsections and commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                                 |
| ----------------------------------- | --------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (2853 rows plus header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                             |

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
| **Total**                                                                | **2853** (357 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                             | Meaning of a match                                                 |
| --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | A **verifiable entry** appears within the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                        | The test corresponds to an identifiable clause                     |
| Incident-history gate             | The test body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) identifies a real failure: `issue #N` / 回归 / 缺陷 / 事故                                                                                                                                                                                                                                                                                                       | The test pins down an incident that actually occurred              |
| Proof gate                        | **Machines cannot decide this** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails both preceding gates is classified as “pending decision” and is never automatically classified as “fails all gates”; the only exception is a test with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be classified as “pending decision” or “no assertions” |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain the
strings `§`/`RFC`/`SPEC`**, so 2403 items were classified as “keep”. The 40-item stratified sample
measured in 0.6-10 found that **half of the citations could not support the assertions**
(mis-citation rate: 50%, 95% interval: 35%–65%)—this measurement was the **direct reason for
abandoning the practice of keeping a test based on a single citation**. After tightening, only
section-number forms are accepted, and **having a citation still does not mean that the citation
supports the assertion**—all clause references are therefore classified only as “pending
verification”. (This sampled audit was repealed and deleted in 0.6-19: as the audit pool shrank with
test retirement, 38 items from the original sample no longer existed, and `--check` always reported
“38 missing, 38 extra”; the conclusion is retained, but the audit artifacts are no longer
maintained.)

Rationale for the file-header radius: this repository’s convention is to write “回归背景：issue #N”
in the file header and not repeat it in each test’s comments; looking only at a test’s own comments
would miss the incident history of the entire file (measured: 7 items in the test-own radius, 291
items in the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “keep”** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral-criteria
  surface);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and crossing the process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                    |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two possibilities: the incident-history gate matches, or the proof gate applies (spec-shaped directory / current-state anchor name)                                                   |
| Pending verification | A clause is cited (with a section number, or citing an entire RFC without a section number), but the citation has not been manually confirmed—a human must verify it before it can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                       |
| Pending decision     | Both gates fail, but there are strong assertions; the machine reaches no conclusion                                                                                                        |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                | Count    |
| ------------------------------------------------------------------- | -------- |
| Clause (with a verifiable entry)                                    | 1069     |
| Incident history                                                    | 622      |
| Proof (spec-shaped criteria surface / current-state anchors)        | 585      |
| Pending decision (both gates fail; proof gate awaits manual review) | 571      |
| Fails all gates (no assertions in the body)                         | 6        |
| **Total**                                                           | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1207** | 737 (+470)                        |
| Pending verification | 1350     | 1054 (+296)                       |
| Pending decision     | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2853** | 2055 (+798)                       |

Composition of “keep”: 1207 = 585 proof-gate items (526 in the spec-shaped criteria surface + 59
current-state anchors) + 622 incident-history-gate items. File-level count: of 357 test files, the
**clause gate** covers **129**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
pre-4.9.11 baseline table (2811), 19 items were added (P0-a/S2/S3 representation-layer guards, 4
true hkt criteria, and P3 criteria such as phantom arguments, conflict sets, and ignored fields),
and none were removed; renamed items are recalculated by name. The row count is 2830, with every key
recorded in the TSV.

The latest full regeneration (after the 4.9.11 type-representation consolidation) produced 2830
rows, matching the current tree key by key (`--check` exits with code 0).

### Two Changes in Criteria at the 0.6-19 Tightening Point

1. **Composition of “keep”**: 737 = 424 proof-gate items (390 in the spec-shaped criteria surface +
   34 current-state anchors) + 313 incident-history-gate items. Of the original 2897 items, the 2121
   that had been kept “on the strength of a single citation” are now classified as pending
   verification (after the 0.6-19 repeal of the sampled audit, the 9 items previously classified as
   “keep because the audit confirmed actual support” also became pending verification—clause
   references no longer have an “audit-confirmed” tier).
2. **Incident-history gate 47 → 313**: this was not an increase in incident history, but a
   **relabeling**—in 0.6-9, an item matching both the clause and incident-history gates was recorded
   under the clause gate. After tightening, the clause gate no longer automatically resulted in
   “keep,” so such items had to be caught by the incident-history gate, and their count was folded
   into that gate. The total number kept therefore remained unchanged (those tests were also
   classified as “keep” in 0.6-9).

The file-level count at that time: of 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the first baseline for comparison. The reasons for each difference are
listed individually:

| Item                            | 0.6-2 survey                  | Current                                                                                                      | Reason for the difference                                                                                                                                                                                                                                                                            |
| ------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                         | Two items were added after 0.6-2 (the E3005 and E3022 check-criteria regression tests), then 21 assertion-free tests were deleted under the first batch, 11 weak-assertion tests under the second batch, 2 under the third batch, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                          | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                              |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 items                                                                        | The criterion was tightened from “the strings appear” to “there is a section number `§<number>`”, nearly halving the file count; the fifth batch retired 902 items, and after the 0.6-19 repeal of the sampled audit, another 9 moved from “keep” to pending verification                            |
| Incident signals                | 442 items / 148 files         | 313 items within the gate; three radii: test-own 7 / file-header 291 (38 files) / whole-file 1218 (79 files) | The 148 files in the 0.6-2 survey covered a broader scope than the current whole-file radius of 79 files and used a larger vocabulary; the current census strictly follows the four signals on the card                                                                                              |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                   | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the mandate                                                                                                                                                                                       |
| Weak assertions                 | 473 (14%)                     | See the “assertion summary” column in the TSV                                                                | The counting units differ: 0.6-2 counted the pattern “asserts only is_ok/is_some”, whereas the current census uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                           |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2403
   items were classified as “clause/keep”, and the sampled audit measured a 50% mis-citation rate
   (95% interval: 35%–65%)—“citing a clause” and “having a citation that supports the assertion” are
   different things, and the old criterion treated the former as the latter. (This sampled audit was
   repealed and deleted in 0.6-19; the conclusion is retained, and the reason for deletion is given
   in “Repeal of the Sampled Audit” below.)
2. **After tightening, approximately 1202 items truly have clause support** (range: 846–1557); the
   rest either need pending verification or should be classified under the incident-history
   gate/proof gate.
3. **The retirement surface is unrelated to clause mis-citations**: the 136 candidates had nothing
   to do with clauses (no assertions/weak assertions); the first batch retired 21 items, the second
   batch retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15
   criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and
   the fifth batch removed 1353 using the mechanical rule “within the same symbol and result
   category, keep only the strongest item”, reducing the candidates to 61. The fifth batch’s
   retirement volume by gate was: clause 902 · pending decision 428 · proof 23 · incident history 0
   · fails-all 0—**not a single incident-history-gate or zero-assertion item was removed**.
4. **The incident-history gate is the largest legitimate source of “keep”** (313 items): it
   demonstrates that “pinning down an actual incident” is more reliable than “copying a sentence
   from an RFC”.

## First Retirement Batch (Executed on 2026-11-06)

**Batch 1: of the 26 “assertion-free” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 retained** (a single directory cluster; criterion = all **three gates** in Part Seven
of coding-rules fail: no clause gate, no incident-history gate, and no assertions in the body). The
item-by-item decisions and “same-cell coverage” are given by the 0.6-11a decision table (21
deletions / 5 retentions); this page does not repeat the rationale and records only the execution
results.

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
- **5 retained** (the decision table could not identify alternative coverage, so they were retained
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Second Retirement Batch (Executed on 2026-11-06)

**Batch 2: of the 18 “weak-assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 retained** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates** in Part Seven of coding-rules fail: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—it does not pin down binding power or the parsing result).

The difference from the first batch must be stated explicitly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero incremental
criteria”, not “there are no assertions”—every item selected for deletion identifies a **unit-level
alternative coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The alternative
  coverage for each item follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and has stronger assertions (it pins down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 retained**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the rationale for each is recorded in the commit message (Task 0.6, second
  test-retirement batch). There are two categories of retention rationale: **the proof gate
  applies** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  **only unit-level checks** for their corresponding facts, and no second unit test in the
  repository observes them), and **the incident-history gate applies** (`break_removed` /
  `continue_removed` identify #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals — fixed.**

The old implementation balanced braces to obtain the function body without distinguishing real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so the balance was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was truncated to the end of the file, causing the “assertion summary” to
capture the remainder of the file (`matchesx11 assertx24 …`) and the item to be classified as
“pending decision” rather than “retirement candidate”—**a misclassification**.

Fix: add `mask_noncode`, first replace the contents of string literals / character literals / line
comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines exactly, so line numbers and line counts do not change),
and only then balance the braces. **The mask is used only to locate function-body boundaries**;
assertion statistics and the incident-history gate still read the original source, and the criteria
themselves have not been relaxed. `--selftest` gained four cases (paired/unpaired braces in ordinary
strings, and braces in raw strings and block comments), each followed by a sentinel test—the old
implementation selected the wrong boundary in all four cases, while the new implementation selects
all four correctly.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (the old implementation balanced raw braces; the new implementation balances braces
after masking), with any difference in boundary counting as affected. Of the 3413 repository-wide
tests, the old implementation selected the wrong boundary for **11**:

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

Of the other 9, **8 affected only the “assertion summary” column** (with no change in
classification), and **1 did not change even the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contained no assertion keywords). The individual changes in the 8 summaries are recorded
in the commit message.

| Test name                   | File                                          | Old classification                  | New classification                          | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending decision / Pending decision | Pending decision / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number, issue/regression/defect/incident term, etc. ⇒ both the clause gate and incident-history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                               |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending verification**           | The old implementation truncated the function body to the end of the file and swallowed text containing “回归 / 缺陷 / 事故”, incorrectly triggering the incident-history gate; the real function body contains no such wording ⇒ the incident-history gate no longer applies; the file header contains verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches, but it has not been confirmed by the sampled audit ⇒ pending verification |

The distribution consequently changed: clause 1713 → 1714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2121 → 2122 · pending decision 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count remained unchanged (3413)**—this round changed only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed on 2026-11-07)

**Batch 3: the 5 retirement candidates under `src/middle/passes/codegen/tests/` were adjudicated
item by item; 2 were retired and 3 retained.** (a single directory cluster = the tested module
`middle::passes::codegen`; criterion = all **three gates** in Part Seven of coding-rules fail.)

This batch retains the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests belong
to the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from the
    function name): both consist of `run_fixture()` + `assert_slot_is_42(&interp)`. Its doc comment
    claims to verify that “the `execute_module` entry path returns non-Void”, but the body never
    observes the return value of `execute_module` (`run_fixture` discards it with `.expect(...)`)—
    the claimed intent was not implemented, and the function body is a pure duplicate ⇒ zero
    incremental criteria. Alternative coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file strictly covers it:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical in shape to the inline `Symbol` in this
    item). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walk the layers via
    `scope.get(name)`; if not found, return `None`) ⇒ this item contributes nothing. Alternative
    coverage = `test_scope_nesting`.
- **3 retained**:
  - `test_global_slot_store_then_load_roundtrip`—the **only** observation point for the path that
    “does not use serialization to connect directly to execution” (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for a
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no other case in the repository
    causes `to_reg` to overflow). `is_err()` is a discriminating assertion (it fails if the guard is
    removed), not merely “proof that it did not panic”.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

### One Census Blind Spot Exposed by This Batch (**Fixed in 0.6-15**, See “Generator Criterion Correction” Below)

The census’s recognition of “delegated assertions”, `\b(assert|check)[A-Za-z_]*\s*\(`, **could not
match helper names containing digits**: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion— and 2 of the 5 candidates in this
batch were consequently misclassified as “no assertions in the body”.

After reviewing all 15 repository-wide “fails all gates” items item by item (broadening helper names
to include digits and additionally recognizing the `match` + `panic!` form), it became clear that:
**4 actually contain assertions**—3 use the numeric helper above (`assert_slot_is_42`), and 1 is
`src/backends/interpreter/tests/weak.rs`’s `test_weak_from_arc` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it does in fact assert). The
remaining 11 truly contain no assertions.

**Applying the machine’s “fails all gates” classification directly to these 4 would have wrongly
deleted tests with criteria**—they were not deleted because this batch was adjudicated manually; see
“Generator Criterion Correction (0.6-15)” below for the generator-side fix.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411); it
changes only how the generator recognizes whether a test body “contains assertions”.

### What Was Fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match calls such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “having no assertions at all in the body”.
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in an arm, so `assert!` is not visible to the lexer (test-specification rule
   6.1 requires `assert!(matches!(...))`, but existing code has this form). Recognition method: scan
   the expression after the `match` keyword up to the first `{`, then determine the block boundary
   by **balancing braces**; the form counts only if `panic!(` appears within the block. **The
   decision is made on masked lines**— braces in strings and comments do not participate in
   balancing, and `panic!` in comments is not treated as an assertion.

### Classification Differences: 3 (Gate and disposition changed)

| Test name                                           | File                                           | Old classification                     | New classification                  | Basis                                                                                                                                                                                                                                                              |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all gates / Retirement candidate | Pending decision / Pending decision | The body contains `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, but the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending decision / Pending decision | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern could not match it; it is now recognized as an assertion                                                                                           |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending decision / Pending decision | Same as above (the serialization round-trip item)                                                                                                                                                                                                                  |

Another **77 items changed only in the “assertion summary” column** (their gate and disposition were
unchanged): most gained `match_panicxN` in the summary (the body contains a `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3;
`src/package/tests/cache.rs`: 1—helper names containing digits).

**The relaxation changed only the “fails all gates” classification**: that classification is the
machine’s **confident verdict** (there is not a single assertion in the body), and its criterion is
a hard requirement; a “retirement candidate” is only a pool awaiting manual review, and the size of
that pool is not a verdict. All other classifications, including the weak-assertion pool, follow the
original criteria. Result: gate—fails all gates 14 → 11 · pending decision 923 → 926;
disposition—retirement candidate 103 → 100 · pending decision 411 → 414.

### Existing 11 “Fails All Gates” Items: Item-by-Item Review Conclusions

After reading all 11 repository-wide “fails all gates” items in their original form, **all 11 truly
contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and no
`#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                         |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, guaranteeing only that it does not crash                             | Truly assertion-free (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly assertion-free                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Truly assertion-free                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly assertion-free                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly assertion-free                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly assertion-free                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly assertion-free (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly assertion-free (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly assertion-free (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Truly assertion-free                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly assertion-free                                      |

Five of these (`test_normalizer_context` and the 4 items in reducer.rs) were classified as “keep” in
the 0.6-11a decision table because **no alternative coverage could be identified**; the conclusions
of this review agree with that table.

### Reverse Spot Check: Was the Relaxation Too Broad?

Five items were selected with a fixed seed (20261107) from the 88 items newly recognized as
assertions, and their original source was read to confirm that they genuinely assert:

| Spot-check item                                             | File                                                 | Assertions in the original source                                                                                                            |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; `panic!("Expected AssocType")` if it does not match                                              |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type; `panic!("不是 Dynamic 变体…")` if it does not match                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation was not too broad**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment;
neither may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **failed**, with exit code 1;
the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the entire state.

## Fourth Retirement Batch (Executed on 2026-11-07)

**Batch 4: of the 10 “retirement candidates” in the directory cluster `src/backends/interpreter/`
(the test directories of the interpreter backend), 1 was retired and 9 retained** (a single
directory cluster, with all three files read together before adjudication: `tests/bytecode_load.rs`:
4 items · `tests/weak.rs`: 2 items · `executor/tests/debug.rs`: 4 items). Criteria = the **three
gates** in Part Seven of coding-rules; retention criterion = “a unit-level observation point can
only be replaced by another unit test; corpus/integration tests belong to the process-boundary
layer”; **deletion must identify a specific alternative coverage test name; if it cannot be
identified or understood, the item is retained**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step before
  obtaining `capture_stack`), and its assertions are **strictly stronger**: it asserts that the
  stack is non-empty and that `stack[0].function_name == "main"` (pinning down the top-of-stack
  position), whereas the listed item asserts only `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient)— the former being true necessarily implies the latter ⇒ zero
  incremental criteria.
- **9 retained**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each original source,
  they are each the **only unit-level observation point** for a property (the distinct load
  magic/version branches, the YXBC routing layer, the Some/None sides of Weak, stepping with no
  frames, step_out popping the stack, and running to completion with an empty stack), and no
  alternative unit test could be identified ⇒ retained under the hard requirement. The item-by-item
  rationale is recorded in the commit message (the decision table is not included in this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` 1
  line and `+#[test]` 0 lines; the dominating test, `test_capture_stack_during_execution`, passes on
  its own. Census: retirement candidate 99 → 98 · pending decision 925 → 924 · clause 1713 ·
  incident history 313 · proof 447 · fails all gates 11 · pending verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Fifth Retirement Batch (Executed on 2026-11-07)

**Batch 5: 1353 unit tests were retired in bulk using the mechanical rule “within the same symbol
and result category, keep only the strongest item”** (only unit tests under `src/**/tests/**` were
changed; not a single item on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without item-by-item argument)**: for the same tested symbol and
  the same assertion-result category, retain only the item with the strongest assertions and delete
  the rest.
  - Tested symbol = a repository-internal symbol called in the test body (including one level of
    propagation through a helper in the same file); when multiple symbols are reached, classify by
    the **primary symbol** (the first repository-internal call). Symbols are qualified by their
    repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when equally strong within a group, retain
    the first one to appear in the file.
  - If a test asserts multiple categories (so that no primary category can be determined), **retain
    it**; do not guess.
- **Three exceptions (not one item removed)**: ① items whose name or comment identifies `issue #`
  / 回归 / 缺陷 / 事故 (incident-history gate); ② items for which only one test exists for a symbol
  (removing it would leave that symbol without a unit-level observation point); and ③ items with
  `#[should_panic]` that are the symbol’s only should_panic case. Zero of the 313
  incident-history-gate items and the 11 “fails all gates” items were retired.
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  1353 lines and `+#[test]` 0 lines. Census (by gate, current values after the 0.6-19 repeal of the
  sampled audit): clause 808 · incident history 313 · proof 424 · pending decision 499 · fails all
  gates 11. Census (by disposition, current values): keep 737 · pending verification 1054 · pending
  decision 203 · retirement candidate 61. The batch’s retirement volume by gate was: clause 902 ·
  pending decision 428 · proof 23 (0.6-19 reclassified 9 items “confirmed by the audit as genuinely
  supported” as pending verification, so the current values by gate and by disposition differ from
  those at the fifth batch’s initial consolidation).
- **Cleanup accompanying deletions**: helper functions used only by deleted tests, imports that
  became unused, and fields that became unnecessary were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 items originally classified as “keep”
  were nevertheless deleted by this batch’s rule—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain terms**
  such as “guard” and “preserves”, for example `test_while_guard_scope_balanced`) and 6 items whose
  clause support had been confirmed by the audit. This batch followed the closed list of the card’s
  three exceptions and did not additionally protect these two categories; to restore them, simply
  fill them back in using the retention/deletion comparison table in this page.
- **Failure and repeal of the sampled audit**: the 40-item sample was drawn from the test pool with
  a fixed seed, and after the fifth batch’s retirement 38 items from the original sample no longer
  existed; the audit’s `--check` therefore always reported “38 missing, 38 extra”. This sampled
  audit was repealed and deleted in 0.6-19 (its script, data file, and the generator’s dependency on
  it were all removed); see “Repeal of the Sampled Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the entire batch.

## Sixth Retirement Batch (Executed on 2026-11-26)

**Batch 6: mechanism rollback from the 4.9.9 narrowing round—28 tests removed with their mechanisms
were retired, while 4 prohibition criteria had never been admitted to the baseline.** This batch
does not use the three gates to decide whether tests “should be kept”; instead, the mechanisms under
test were **rolled back in their entirety**: the criteria written for the six rounds before 4.9.9
for downstream ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / the E5006 prohibition at the
import-name resolution point) were retired along with the mechanisms—there was no object left to
test. These deletions are recorded as a “batch” under coding-rules 7.3 and do not enter the
retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 items → 2 (28 deleted: 27
    downstream-mechanism criteria from the first six rounds plus 1 alias-import named-argument
    criterion). The 2 retained items pin down the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired as an
    entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit
    nor that version’s baseline table included it; after the prohibition was withdrawn, there was no
    object to test, so this batch does not decrement the baseline table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture’s
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. The baseline is stated separately: **relative to direct parent `ac810e97`, 405 → 404
    lines** (the intermediate state had included this fixture); **relative to the pre-4.9.9 baseline
    `08ccacc5`, 403 → 404 lines** (+1 for the base fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained items = **incident-history gate** (they pin down a real
  defect registered in 4.9.9: cross-unit named arguments could not obtain the declaration-time
  parameter name, leaving `E1014 available` empty); most of the 28 retired items were originally
  incident-history-gate items, but the reason for this batch’s deletion was **not** the three gates
  (it was not a judgment that they were worthless); it was the rollback of the mechanism under test.
- **Alternative coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no alternative
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration items) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable in the public syntax, but it is a
  defensive guard, and the unit test prevents its accidental deletion).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2680 items / 334 files;
  the previous baseline table had 2688 items → the current tree has 2680 items (−8); 1 item exists
  in the current tree but not the old table, and 9 items exist in the old table but not the current
  tree; 0 items with the same key had their contents recalculated.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the entire batch.

## Repeal of the Sampled Audit (0.6-19)

**Rationale**: the sampled audit (0.6-10) measured the “actual support rate of clause citations”,
but after 0.6-18 the retention rule no longer considers citations (it changed to “within the same
symbol and result category, keep only the strongest item”, reducing the test pool from 3408 to
2055). Of the original 40 sample items, 38 no longer existed, so the audit’s `--check` always
reported “38 missing, 38 extra”—keeping it would only produce a continuous alarm. It was therefore
**repealed and deleted**.

**What was deleted**: the sampled-audit script under `scripts/dev/` (the one that reproduced the
40-item sample with a fixed seed) and its JSON data file (40 item-by-item decisions and rationales).

**The generator’s dependency was removed in sync**: the generator previously read that JSON file and
classified “audit-confirmed actual support” as “clause gate + keep”; that branch has been
deleted—**clause references no longer have an “audit-confirmed” tier** and are always classified as
“clause / pending verification”.

**Distribution changes** (none of the 2055 repository-wide `#[test]` items was changed, and the TSV
was regenerated): keep 746 → 737 (−9: the 9 items previously confirmed by the audit as genuinely
supported moved back to pending verification); pending verification 1045 → 1054; by gate: clause 811
→ 808, pending decision 496 → 499 (all others unchanged: incident history 313 · proof 424 · fails
all gates 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the entire batch.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recalculate and overwrite the TSV (both outputs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical classification only, and states its boundaries honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “assertion-free”—the first batch of 26 items (21 retired / 5 retained) and the
  second batch of 18 items (11 retired / 7 retained) were all manually reviewed function body by
  function body.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/character literals and comments throw off the balance,
  truncating the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated to the end of the file, and the “assertion summary” captured the remainder of the
  file, classifying it as “pending decision” rather than “retirement candidate”. The generator now
  masks non-code regions first (strings / character literals / line comments / block comments / raw
  strings) and only then balances the braces; see “Generator Correction” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—any test containing such a call was
  misclassified as “having no assertions at all in the body”. At the time, the measurement showed
  that 4 of the repository-wide 15 “fails all gates” items actually contained assertions (3 numeric
  helpers + 1 `match` + `panic!` form). The name portion has now been broadened to `[A-Za-z0-9_]*`,
  and recognition of the `match` + `panic!` form has been added; see “Generator Criterion
  Correction” below.
- **The proof gate is not adjudicated**: every test that “fails both gates” is classified only as
  “pending decision” or “retirement candidate”; the generator does not announce that it “should be
  deleted”.
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (the 0.6-2
  survey measured only 1%, which does not constitute a retirement surface).
- **Clause references are always pending verification**: a verifiable section number in the file
  header only means that the test “corresponds to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it is supported, so even a
  clause-gate match only reaches “pending verification” and requires human verification before the
  test can be kept.

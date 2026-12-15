---
title: 'Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / incident-history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable, entry-by-entry
adjudication table. The clause-gate sample audit (40 entries) once measured the proportion of cases
where “a clause was cited but the citation could not support the assertions” and **tightened the
criteria** accordingly; that audit was abolished and deleted in 0.6-19. **This page and the
generator itself are read-only with respect to tests**; test retirement is carried out in batches
(one commit per batch, revertible as a whole with `git revert`), and execution results are recorded
in the batch-retirement subsections below and in commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                    |
| ----------------------------------- | ------------------------------------------------------------------------------------------ |
| `docs/src/dev/test-gate-census.tsv` | Entry-by-entry adjudication table (3349 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check`, supports `--selftest`)                          |

## Criteria

### Scan scope

Every `#[test]` in every `.rs` file under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                         | Count                |
| ----------------------------------------------------------------------------- | -------------------- |
| Root package lib (`src/`, including the `tests/` subdirectory of each module) | 2194                 |
| `tests/integration`                                                           | 470                  |
| `tests/formatter_integration.rs`                                              | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                         | 2 / 1                |
| `tools/`                                                                      | 83                   |
| `benches/`                                                                    | 9                    |
| **Total**                                                                     | **3349** (391 files) |

### Machine criteria for the three gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Meaning of a hit                                                   |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | Within the first 25 lines of the file header, a **verifiable reference** appears: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                            | The test maps to an identifiable clause                            |
| Incident-history gate             | The test function body, function doc comment, or **file header** (`//! Regression context: issue #226`, for example) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                 | The test pins an incident that actually occurred                   |
| Proof gate                        | **The machine cannot determine this** (“If replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails the first two gates is always classified as “pending decision” and is never automatically classified as “neither gate passes”; the sole exception is a body with **not a single assertion** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | It can only be classified as “pending decision” or “no assertions” |

Rationale for tightening: the 0.6-9 clause gate only required the tokens `§`/`RFC`/`SPEC` to appear
in the file header, so 2403 entries were classified as “keep.” The actual 40-entry stratified sample
in 0.6-10 measured: **half of the citations could not support the assertions** (incorrect-citation
rate 50%, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning “keep based
on a single citation.”** After tightening, only section-number forms count; moreover, **having a
citation still does not mean the citation supports the assertion**—all clause citations go only as
far as pending verification. (The sample audit was abolished and deleted in 0.6-19: as the test pool
shrank through retirement, 38 entries from the original sample no longer existed, so `--check`
always reported “missing 38 entries, 38 extra entries”; the conclusion is retained, but the audit
artifacts are no longer maintained.)

Rationale for the file-header radius: this repository’s convention is to write “Regression context:
issue #N” in the file header rather than repeat it in each test comment; looking only at the test’s
own comment would miss the history of the entire file (measured: 7 entries within the test's own
radius, 291 within the file-header radius).

### Categories that are never retired

The following tests are **always kept** and do not enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral-criteria
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and traversing a process boundary);
- Status-quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Semantics of each disposition

| Disposition          | Meaning                                                                                                                                                                                        |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two possible sources: a hit on the incident-history gate, or the proof gate (spec-shaped directories / status-quo anchor names)                                                           |
| Pending verification | Cites a clause (with a section number, or only an entire RFC without a section number), but the citation has not been manually confirmed—it must be human-verified before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires human review                            |
| Pending decision     | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                          |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init test rewrite, batch D53, L3-1b S1, batch 7e, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                    | Count    |
| ----------------------------------------------------------------------- | -------- |
| Clause (with a verifiable reference)                                    | 1216     |
| Incident history                                                        | 653      |
| Proof (spec-shaped criteria surface / status-quo anchor)                | 768      |
| Pending decision (both first two gates fail; proof awaits human review) | 706      |
| Neither gate passes (no assertions in the body)                         | 6        |
| **Total**                                                               | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1421** | 737 (+684)                        |
| Pending verification | 1554     | 1054 (+500)                       |
| Pending decision     | 299      | 203 (+96)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3349** | 2055 (+1294)                      |

Composition of the keeps: 1421 = 768 from the proof gate (702 spec-shaped criteria-surface entries +
66 status-quo anchors) + 653 from the incident-history gate. File-level count: among 391 test files,
the **clause gate** covers **149**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
baseline table before 4.9.11 (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
four genuine HKT criteria, and P3 criteria such as phantom arguments, conflict sets, and field
omission), and 0 were removed; renamed entries are recalculated by matching names. There are 2830
rows, with every key recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2830 rows,
key-for-key consistent with the current tree (`--check` exits 0).

### Two criteria changes at the 0.6-19 tightening point

1. **Composition of the keeps**: 737 = 424 from the proof gate (390 spec-shaped criteria-surface
   entries + 34 status-quo anchors) + 313 from the incident-history gate. The 2121 entries among the
   original 2897 that were “kept merely because of a single citation” now fall under pending
   verification (after 0.6-19 abolished the sample audit, the 9 entries previously classified as
   “audit-confirmed genuine support” and kept were also moved to pending verification—clause
   citations no longer have an “audit-confirmed” tier).
2. **Incident-history gate 47 → 313**: these are not newly added incident-history entries, but a
   **label reclassification**—in 0.6-9, entries that hit both the clause and incident-history gates
   were recorded under the clause gate. After tightening, a clause hit no longer automatically means
   “keep,” so these entries must be caught by the incident-history gate, and their count is folded
   into that gate. The total number of keeps is therefore unaffected (this batch was also kept in
   0.6-9).

File-level metrics at the time: among 285 test files, **136** had a **verifiable section number** in
the file header (the old 0.6-9 criterion identified 221).

## Reconciliation of the 0.6-19 snapshot with the 0.6-2 survey

The 0.6-2 survey figures are the first-version comparison baseline. The reasons for each difference
are listed below:

| Item                                  | 0.6-2 survey                  | This snapshot                                                                                                     | Reason for the difference                                                                                                                                                                                                                                                                                               |
| ------------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`             | 3443                          | 2055                                                                                                              | Two entries were added after 0.6-2 (the check-criteria regression tests for E3005 and E3022); 21 no-assertion tests were then deleted under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third-batch list, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files                  | 296                           | 285                                                                                                               | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                                                 |
| Clause gate                           | 227 files (77%)               | 136 files after tightening; 808 entries                                                                           | The criterion was tightened from “the token appears” to “there is a section number `§<number>`,” nearly halving the file count; the fifth batch retired 902 entries, and after the 0.6-19 sample audit was abolished, another 9 entries moved from “keep” to pending verification                                       |
| Incident-history signals              | 442 entries / 148 files       | 313 entries within the gate; three radii: test itself 7 / file header 291 (38 files) / whole file 1218 (79 files) | The 148 files in the 0.6-2 survey are broader than the current whole-file radius of 79 files because their vocabulary and scope are larger; the current census strictly uses the four signals specified by the gate                                                                                                     |
| Characterization-based strong signals | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                      | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gate's authority                                                                                                                                                                                                |
| Weak assertions                       | 473 (14%)                     | See the TSV “assertion summary” column                                                                            | The counting units differ: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas the current census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                            |

## Historical 0.6-19 conclusion summary

1. **The clause gate had previously been substantially inflated**: under the old criterion, 2403
   entries were classified as “clause/keep,” but the sampled measurement found a 50%
   incorrect-citation rate (95% interval 35%–65%)—“citation” and “a citation that supports the
   assertion” are different things, and the old criterion treated the former as the latter. (The
   sample audit was abolished and deleted in 0.6-19; the conclusion is retained. See “Abolition of
   the Sample Audit” below for the reason for deletion.)
2. **After tightening, approximately 1202 entries genuinely have clause support** (range 846–1557);
   the rest either require pending verification or should have been judged through the
   incident-history/proof gates from the outset.
3. **The retirement surface is unrelated to the clause miscitation surface**: the 136 candidates
   were unrelated to clauses (no assertions/weak assertions); the first batch retired 21, the second
   batch retired 11, the generator correction added 1, the third batch subtracted 2, the 0.6-15
   criterion correction subtracted 3, the redundancy scan subtracted 1, the fourth batch subtracted
   1, and the fifth batch subtracted 1353 (using the mechanical rule “for the same symbol and result
   category, retain only the strongest entry”), leaving 61 candidates. The fifth-batch retirement
   volume by gate: clause 902 · pending decision 428 · proof 23 · incident history 0 · neither gate
   passes 0—**not one entry from the incident-history gate or the zero-assertion line was removed**.
4. **The incident-history gate is the largest legitimate source of keeps** (313 entries): it
   demonstrates that “pinning a real incident” is more reliable than “copying a sentence from an
   RFC.”

## First retirement batch (executed 2026-11-06)

**First batch: retire 21 and retain 5 of the 26 “no assertion” tests in
`src/frontend/core/types/eval/tests/`** (a single directory cluster; criterion = all **three gates
fail** under Part Seven of coding-rules: no clause gate, no incident-history gate, and not a single
assertion in the body). The entry-by-entry adjudications and “same-slot coverage” are provided by
the 0.6-11a adjudication table (delete 21 / keep 5); this page does not repeat the reasons and
records only the execution result.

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
- **5 retained** (the adjudication table could not identify replacement coverage, so they are kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Second retirement batch (executed 2026-11-06)

**Second batch: retire 11 and retain 7 of the 18 “weak assertion” tests in
`src/frontend/core/parser/pratt/tests/nud.rs`** (a single directory cluster = the Pratt
prefix-parsing module; criterion = all **three gates fail** under Part Seven of coding-rules: no
clause gate, no incident-history gate, and the body contains only weak assertions such as
`is_some()` / `is_none()`—neither binding power nor the parse result is pinned).

The difference between this batch and the first batch must be stated clearly: these tests **do
contain assertions** and are not empty tests. The retirement reason is “all three gates fail + zero
criterion increment,” not “no assertions”—every entry selected for deletion identifies a
**same-module unit-level replacement test**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry traverses the **same** `parse_expression → parse_prefix → prefix_info`
  path and makes stronger assertions (pinning the AST shape instead of merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 retained**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the entry-by-entry reasons (task 0.6, second
  test-retirement batch). The retention reasons fall into two categories: **the proof gate holds**
  (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole
  **unit-level** inspection points for their respective facts, and no second unit test in the
  repository observes them), and **the incident-history gate holds** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator correction (0.6-13)

**`body_span` truncates a function body when it encounters braces inside literals — fixed.**

The old implementation found function bodies by balancing braces and did not distinguish real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so the balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “assertion summary”
to take the rest of the file (`matchesx11 assertx24 …`) and the entry to be binned as “pending
decision” rather than “retirement candidate”—**the wrong bin**.

Fix: add `mask_noncode`, first replace the contents of string literals / character literals / line
comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`) with
spaces (newlines are preserved exactly, so line numbers and line counts do not change), then balance
the braces. **The mask is used only to find function-body boundaries**; assertion statistics and the
incident-history gate still read the original source, and the criteria themselves have not been
relaxed. `--selftest` adds four cases (paired/unpaired braces in ordinary strings, braces in raw
strings and block comments, and braces in character literals), each followed by a sentinel test—the
old implementation obtained the wrong boundary in all four cases, while the new implementation
obtains all four correctly.

### Tests affected by the same bug: 11

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced literals directly; the new implementation balances
them after masking). Any entry with a different boundary is affected. Among all 3413 tests in the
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

### Bin differences before and after the fix: 2

Of the other 9, **8 affected only the “assertion summary” column** (their bins did not change), and
**1 did not change even its summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, and that line contains no assertion keyword). The 8
summary changes are listed entry by entry in the commit message.

| Test name                   | File                                          | Old bin                             | New bin                                     | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending decision / Pending decision | Pending decision / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the function body has a § section number or issue/regression/defect/incident ⇒ both the clause and incident-history gates fail; the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                           |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” falsely classifying it under the incident-history gate; the real function body contains no such wording ⇒ the incident-history gate no longer holds; the file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate hits but has not been confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2121 → 2122 · pending decision 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third retirement batch (executed 2026-11-07)

**Third batch: adjudicate the 5 retirement candidates in `src/middle/passes/codegen/tests/` entry by
entry; retire 2 and retain 3.** (A single directory cluster = the tested module
`middle::passes::codegen`; criterion = all **three gates fail** under Part Seven of coding-rules.)

This batch continues the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests belong to
the process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **literally
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    stripped, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the “`execute_module` entry
    path returns non-`Void`”, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    entry). “A name that was never inserted cannot be found” and “the name cannot be found after it
    is popped” follow the same path in `SymbolScopeManager::lookup` (walk each level through
    `scope.get(name)`, returning `None` when it is not found) ⇒ this entry adds zero increment.
    Replacement coverage = `test_scope_nesting`.
- **3 retained**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that
    “executes directly without serialization” (the serialization variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit observation point for the rejection
    branch where `OperandResolver::to_reg` receives `id > 255` (the bytecode layer has separate
    overflow checks and does not cover this function; no second use case in the repository drives
    `to_reg` out of range). `is_err()` is a discriminating assertion (the test fails if the guard is
    removed), not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### A census blind spot found in this batch (**fixed in 0.6-15**; see “Generator Criterion Correction” below)

The census's recognition pattern for delegated assertions, `\b(assert|check)[A-Za-z_]*\s*\(`,
**cannot match helper names containing digits**: `[A-Za-z_]*` excludes digits, so calls such as
`assert_slot_is_42(&interp)` are **not recognized as assertions**— causing 2 of the 5 candidates in
this batch to be misbinned as “no assertions in the body.”

After reviewing all 15 repository-wide “neither gate passes” entries entry by entry (widening helper
names to allow digits and additionally recognizing the `match` + `panic!` form): **4 actually
contain assertions**—3 use the numeric helper above (`assert_slot_is_42`), and 1 is
`src/backends/interpreter/tests/weak.rs`'s `test_weak_from_arc` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it does assert). The remaining 11
genuinely contain not a single assertion.

**Taking these 4 directly under the machine's “neither gate passes” classification would wrongly
delete tests that contain criteria**—the entry-by-entry human adjudication in this batch prevented
that; the generator-side fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator criterion correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **does not delete any test** (the repository-wide `#[test]` count
remains 3411); it changes only how the generator recognizes “whether the body contains assertions.”

### What was fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern did not
   match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “the body contains no assertions.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in an arm, so no `assert!` macro is visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but the existing code contains this form). Recognition method: scan the
   expression after the `match` keyword to the first `{` (the scanned expression), determine the
   block boundary by **brace balancing**, and count it only if `panic!(` appears in the block. **The
   decision is made on the masked lines**— braces in strings and comments do not participate in
   balancing, and `panic!` in a comment is not treated as an assertion.

### Bin differences: 3 (the gate and disposition changed)

| Test name                                           | File                                           | Old bin                               | New bin                             | Basis                                                                                                                                                                                                                                                              |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending decision / Pending decision | The body contains `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending decision / Pending decision | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern did not match; it is now recognized as an assertion                                                                                             |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending decision / Pending decision | The same applies (the serialization round-trip entry)                                                                                                                                                                                                              |

Another **77 entries changed only the “assertion summary” column** (their gates and dispositions did
not change): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries,
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “neither gate passes” tier**: that tier is the machine's
**confident verdict** (the body contains not a single assertion), and its criterion is a hard
requirement; “retirement candidate” is only a pool awaiting manual review, so the size of that pool
is not a verdict. The weak-assertion pool and all other bins therefore continue to use the original
criterion. Result: gate neither passes 14 → 11 · pending decision 923 → 926; disposition retirement
candidate 103 → 100 · pending decision 411 → 414.

### Existing “neither gate passes” entries: 11; entry-by-entry review conclusions

After reading the source of all 11 repository-wide “neither gate passes” entries, **all 11 genuinely
contain not a single assertion** (including no `assert*` / `check*` helper, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                   | Review conclusion                                          |
| ----------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, merely guaranteeing that nothing crashes                           | Genuinely no assertion (only proves that nothing crashed)  |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                | Genuinely no assertion                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains the context, and discards it                 | Genuinely no assertion                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards it                                                   | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards it                                             | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards it                                    | Genuinely no assertion                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                    | Genuinely no assertion (only proves that nothing panicked) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                              | Genuinely no assertion (only proves that nothing panicked) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                        | Genuinely no assertion (only proves that nothing panicked) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                          | Genuinely no assertion                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertion                                     |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as
**keep** in the 0.6-11a adjudication table because no replacement coverage could be identified; the
conclusion of this review agrees.

### Reverse spot-check: did the relaxation go too far?

Five entries were selected from the 88 entries “newly recognized as assertions” using a fixed seed
(20261107), and their source was read to confirm that they really assert:

| Spot-checked entry                                          | File                                                 | Assertion in the source                                                                                                                    |
| ----------------------------------------------------------- | ---------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` in the matching arm of the `match`; if it does not match, `panic!("Expected AssocType")`                                  |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; if it does not match, `panic!("expected InvalidPackage, got …")`               |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type; if it does not match, `panic!("不是 Dynamic 变体…")`                        |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; if it does not match, `panic!("Expected TokensDelta variant")`                     |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` checks of the error code and message in the matching arm; if it does not match, `panic!("不是 Disproved…")` |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. Reverse controls were also added
to `--selftest`: a `match` with no `panic!`, and a `panic!` appearing only in a comment; neither may
be recognized as an assertion.

### The criteria have teeth (developmental proof)

When the generator is rolled back to the old implementation (`HELPER_RE` without digits + disabling
`match` + `panic!` recognition), all the newly added `--selftest` cases **fail**, with exit code 1;
the new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores everything as
a whole.

## Fourth retirement batch (executed 2026-11-07)

**Fourth batch: retire 1 and retain 9 of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the test directory of the interpreter backend)** (a single directory
cluster; all three files are read together before adjudication: `tests/bytecode_load.rs`: 4 entries
· `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4 entries). Criterion = the **three
gates** under Part Seven of coding-rules; retention criterion = “a unit-level observation point can
only be replaced by another unit test; corpus/integration tests belong to the process-boundary
layer”; **a deletion must identify a concrete replacement-coverage test name; if none can be
identified or the source cannot be understood, retain the test**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file traverses the same path (`make_module` + `load_module_for_stepping`, followed by one
  step before obtaining `capture_stack`), and its assertions are **strictly stronger**: it asserts
  that the stack is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack
  position), whereas the listed entry only asserts `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  criterion increment.
- **9 retained**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source entry, each
  is the **sole unit observation point** for some property (the two branches for load's magic
  number/version differ, the YXBC routing layer, the Some/None sides of Weak, stepping with no
  frames, `step_out` popping the stack, and running to completion with an empty stack), and no
  replacement unit test can be identified ⇒ retain under the hard requirement. See the commit
  message for the entry-by-entry basis (the adjudication table is not included in this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; adjudicated deletion: 1 = `git diff` counts
  `-#[test]` on 1 line and `+#[test]` on 0 lines; the dominant replacement test
  `test_capture_stack_during_execution` passes in isolation. Census: retirement candidate 99 → 98 ·
  pending decision 925 → 924 · clause 1713 · incident history 313 · proof 447 · neither passes 11 ·
  pending verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth retirement batch (executed 2026-11-07)

**Fifth batch: mechanically retire 1353 unit tests using the rule “for the same symbol and result
category, retain only the strongest entry”** (only unit tests under `src/**/tests/**` were changed;
not one entry on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without an entry-by-entry argument)**: for the same tested symbol
  and the same assertion-result category, retain only the entry with the strongest assertion and
  delete the others.
  - Tested symbol = a repository symbol called in the test body (including one level of propagation
    through a helper function in the same file); when multiple symbols are touched, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by repository path and are
    not merged across modules by bare name.
  - Result category = concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong, retain the
    first one in the file.
  - When a test asserts multiple categories (and the primary category cannot be determined),
    **retain it** rather than guessing.
- **Three exceptions (not one entry was removed)**: ① the name or comment names `issue #` /
  regression / defect / incident (the incident-history gate); ② a symbol has only one test (deleting
  it would leave the symbol with no unit observation point); ③ `#[should_panic]` is the only
  should_panic use case for that symbol. The 313 incident-history-gate entries and the 11 “neither
  gate passes” entries had **0 retirements**.
- **Figures**: repository-wide `#[test]` 3408 → 2055; adjudicated deletion: 1353 = `git diff` counts
  `-#[test]` on 1353 lines and `+#[test]` on 0 lines. Census by gate (current values after the
  0.6-19 sample audit was abolished): clause 808 · incident history 313 · proof 424 · pending
  decision 499 · neither passes 11. Census by disposition (current values): keep 737 · pending
  verification 1054 · pending decision 203 · retirement candidate 61. The retirement volume for this
  batch by gate: clause 902 · pending decision 428 · proof 23 (0.6-19 reclassified the 9 entries
  “audit-confirmed as genuinely supported” as pending verification, so the current gate/disposition
  values differ from those at the time the fifth batch was closed).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields that became invalid were all removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two boundary-crossing deletions that must be documented**: 29 entries originally classified as
  “keep” were still deleted by this batch's rule—23 status-quo anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false positives on **domain terms**
  such as “guard” or “preserves,” for example `test_while_guard_scope_balanced`) and 6 entries whose
  clauses were confirmed by the audit to provide genuine support. This batch followed the closed
  list of three exceptions and did not additionally protect these two classes; to restore them, use
  the keep/delete correspondence table on this page.
- **Invalidation and abolition of the sample audit**: the 40-entry sample was drawn from the test
  pool with a fixed seed, and after the fifth batch 38 entries from the original sample no longer
  existed, so the audit's `--check` always reported “missing 38 entries, 38 extra entries.” The
  sample audit was abolished and deleted in 0.6-19 (the script, data file, and the generator's
  dependency on it were all removed); see “Abolition of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth retirement batch (executed 2026-11-26)

**Sixth batch: the mechanism rollback of the 4.9.9 narrowing round—retire 28 tests that were deleted
along with the mechanism; the other 4 prohibition criteria never entered the baseline.** This batch
does not use the three gates to decide what should be kept. Instead, the tested mechanism was
**rolled back as a whole**: the criteria written in the first six rounds before 4.9.9 for downstream
ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / imported-name resolution E5006
prohibition) were retired along with the mechanism—the mechanism no longer exists, so the tests have
no subject under test. Such deletions are registered as a “batch” under coding-rules 7.3 and do not
enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for a
      bare-name import.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria retired as a
    whole—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor
    that version's baseline table included it; after the prohibition was withdrawn, it had no
    subject under test, so this batch does not subtract a row from the baseline table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture's behavior
    no longer holds); the same-named corpus-difference baseline entry was deleted in the same batch.
    The baseline accounting is stated separately: **relative to the direct parent commit `ac810e97`,
    405 → 404 lines** (the intermediate state had contained this fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **the incident-history gate** (they pin a real
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-phase
  parameter name, and `E1014 available` was empty); among the 28 retired entries, most of the
  mechanism criteria added in the first six rounds originally hit the incident-history gate, but the
  deletion reason in this batch **is not the three gates** (they were not judged worthless); the
  mechanism was rolled back.
- **Replacement coverage**: a bare-name-import cross-unit named argument = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (driver: 10 entries + integration: 5 entries)
  are retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable under the public syntax and is a
  defensive guard, and the unit test exists only to prevent accidental deletion).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2680 entries / 334
  files; the previous baseline table had 2688 entries → the current tree has 2680 entries (−8); the
  current tree has 1 entry absent from the old table, and the old table has 9 entries absent from
  the current tree; 0 same-key rows changed in content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Abolition of the sample audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “true support rate of clause references,” but
after 0.6-18 the retention rules no longer inspect references (they changed to “for the same symbol
and result category, retain only the strongest entry,” reducing the test pool from 3408 to 2055). Of
the original 40-entry sample, 38 entries no longer exist, so the audit's `--check` always reports
“missing 38 entries, 38 extra entries”—keeping it would only produce continuous alarms. Therefore,
it was **abolished and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (40 entry-by-entry adjudications and their
bases).

**The generator's dependency was removed in sync**: the generator previously read that JSON and
classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause references no longer have an “audit-confirmed” tier** and always fall under “clause
/ pending verification.”

**Distribution changes** (not one of the repository-wide 2055 `#[test]` entries was touched; the TSV
was regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuinely
supported moved back to pending verification); pending verification 1045 → 1054; by gate: clause 811
→ 808, pending decision 496 → 499 (the others are unchanged: incident history 313 · proof 424 ·
neither passes 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Re-running and self-checking

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (both runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical adjudication; its boundaries are stated truthfully:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not have either prefix, it will be
  misclassified as “no assertions”—the first 26 entries (retire 21 / keep 5) and the second 18
  entries (retire 11 / keep 7) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: the generator uses brace balancing to extract
  function bodies, and braces in string/character literals or comments throw off the balancing and
  truncate the body—`test_prefix_info_lbrace` (which contains `tokenize("{")`) was once truncated to
  the end of the file, causing the “assertion summary” to take the rest of the file and the entry to
  be binned as “pending decision” rather than “retirement candidate.” It now masks non-code regions
  (strings / character literals / line comments / block comments / raw strings) before balancing the
  braces; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not allow digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` are not recognized as assertions—tests containing such calls are
  misclassified as “the body contains no assertions.” At the time, 4 of the repository's 15 “neither
  gate passes” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!`
  form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the `match` +
  `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: any test for which “both first two gates fail” is
  classified only as “pending decision” or “retirement candidate”; the generator never declares that
  the test “should be deleted.”
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (0.6-2
  measured only 1%, which does not constitute a retirement surface).
- **Clause references are always pending verification**: a verifiable section number in the file
  header only means “the test maps to an identifiable clause”; it does not mean that the reference
  supports the assertion. The machine does not adjudicate whether it does, so a clause hit goes only
  as far as “pending verification” and must be human-verified before the test can be kept.

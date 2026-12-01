---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Great Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Great Cleanup)

Prerequisite material for WBS 0.6, “Great Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable per-test decision table.
The clause-gate sample audit (40 cases) once measured the proportion of tests that “cited a clause
but whose assertions were not supported by it” and thereby **tightened the criteria**. That audit
was deprecated and deleted in 0.6-19. **This page and the generator itself only read tests; they do
not modify them.** Test retirement is performed in batches (one commit per batch, revertible as a
whole with `git revert`), and the results are recorded in the per-batch retirement subsections and
commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                               |
| ----------------------------------- | ------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2810 rows plus a header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable; supports `--check` and `--selftest`)                           |

## Criteria

### Scanning Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root-package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 469                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2810** (351 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criterion                                                                                                                                                                                                                                                                                                                                                                                                                               | Meaning of a Match                                                |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable clause** appears within the first 25 lines of the file header: a section-number form such as `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are also checked together with their parent `mod.rs`                                                                                                                                                                             | The test maps to an identifiable clause                           |
| History gate                      | The test function body, function doc comment, or **file header** (such as `//! Regression context: issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                               | The test pins down an incident that actually occurred             |
| Proof gate                        | **The machine cannot decide this** (“If it were replaced by another correct implementation, would it turn red?” requires human judgment). Therefore, every test that fails the first two gates is classified as “Pending judgment,” not automatically as “Neither passes.” The sole exception is a body with **no assertions at all** (including no delegated `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | The machine can only report “Pending judgment” or “No assertions” |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2403 tests were classified as “Keep.” The 40-case stratified sample measured
in 0.6-10 found that **half of the citations did not support the assertions** (50% miscitation rate;
95% interval 35%–65%). This measurement was the **direct reason for abandoning the rule that a
single citation was sufficient to keep a test**. After tightening, only section-number forms are
accepted, and **having a citation still does not mean that the citation supports the
assertions**—every clause citation is classified only as “Pending verification.” (The sample audit
was deprecated and deleted in 0.6-19: as the audit pool shrank with test retirement, 38 entries from
the original sample no longer existed, and `--check` always reported “38 missing, 38 extra.” The
conclusion is retained, but the audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository conventionally places text such as “Regression
context: issue #N” in the file header and does not repeat it in each test's comments. Looking only
at the test's own comments would miss the entire file's history (measured: 7 entries under the
test's own radius versus 291 under the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and project-shaped tests under `tests/project-corpus/**`
  (behavioral-criteria surface);
- Tests under `tests/integration/**`, together with `tests/formatter_integration.rs` and
  `tests/yx_runner*.rs` (spec-shaped and crossing the process boundary);
- Status-quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                                       |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two possibilities: the history gate matched, or the proof gate applies (spec-shaped criteria surface / status-quo anchor name)                                                                           |
| Pending verification | The test cites a clause (with a section number, or citing only an entire RFC without a section number), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | The test fails both gates and its assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                                |
| Pending judgment     | The test fails both gates but has strong assertions; the machine reaches no conclusion                                                                                                                        |

## Distribution (Regenerated on 2026-12-01; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init-test rewrite, batch D53, L3-1b S1, batch 7e, #593 criteria, L3-1 identity switch, and L3-2 display semantics)

| Gate                                                                                | Count    |
| ----------------------------------------------------------------------------------- | -------- |
| Clause (with a verifiable entry)                                                    | 1055     |
| History                                                                             | 603      |
| Proof (spec-shaped criteria surface / status-quo anchor)                            | 580      |
| Pending judgment (neither of the first two gates passes; proof awaits human review) | 566      |
| Neither passes (no assertions in the body)                                          | 6        |
| **Total**                                                                           | **2810** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1183** | 737 (+441)                        |
| Pending verification | 1336     | 1054 (+282)                       |
| Pending judgment     | 232      | 203 (+29)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2810** | 2055 (+750)                       |

Structure of the “Keep” classification: 1183 = 580 proof-gate tests (524 spec-shaped
criteria-surface tests + 56 status-quo anchors) + 603 history-gate tests. At the file level, the
**clause gate** covers **128 of the 351** test files.

Regeneration reconciliation (L3-2 display semantics): 5 entries were added relative to the previous
admitted table, 0 were removed, and 1 entry's content was recomputed
(`test_multifile_cross_unit_same_named_type_alias_imports_stay_distinct`, assertion summary
assertx1→assertx2). The row count is 2810. Per-key records are stored in the TSV.

Latest full regeneration (after the L3-2 display-semantics update): 2810 rows, matching the current
tree key by key (`--check` exits with code 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Structure of the “Keep” classification**: 737 = 424 proof-gate tests (390 spec-shaped
   criteria-surface tests + 34 status-quo anchors) + 313 history-gate tests. Of the original 2897
   tests, the 2121 that were “kept on the strength of a single citation” are now classified as
   Pending verification. After the sample audit was deprecated in 0.6-19, the 9 tests previously
   classified as “audit-confirmed genuine support” also became Pending verification—clause citations
   no longer have an “audit-confirmed” tier.
2. **History gate 47 → 313**: these are not newly discovered histories, but a **relabeling**—in
   0.6-9, a test that matched both the clause and history gates was recorded under the clause gate.
   After tightening, a clause no longer automatically resulted in “Keep,” so the history gate had to
   catch these tests, and their counts were folded into the history total. The overall “Keep” total
   was therefore unaffected (these tests were also classified as “Keep” in 0.6-9).

At that time, the file-level count was: of 285 test files, **136** had a verifiable section number
in the file header (the old 0.6-9 criterion matched 221 files).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey numbers are the baseline for the first version. The reasons for each difference are
listed below:

| Item                             | 0.6-2 Survey                  | Current                                                                                                                                                     | Reason for the Difference                                                                                                                                                                                                                                                                     |
| -------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`        | 3443                          | 2055                                                                                                                                                        | 2 tests were added after 0.6-2 (check-criteria regression tests for E3005 and E3022); 21 assertion-free tests were removed under the first batch, 11 weak-assertion tests under the second batch, 2 under the third batch, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files             | 296                           | 285                                                                                                                                                         | The fifth batch retired 11 whole files                                                                                                                                                                                                                                                        |
| Clause gate                      | 227 files (77%)               | 136 files after tightening; 808 tests by count                                                                                                              | The criterion was tightened from “the terms appear” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 tests, and after the sample audit was deprecated in 0.6-19, another 9 tests moved from “Keep” to Pending verification            |
| History signals                  | 442 tests / 148 files         | 313 tests within the gate; three radii: 7 under the test's own radius / 291 under the file-header radius (38 files) / 1218 across the whole file (79 files) | The 148 files in the 0.6-2 survey were broader than the current whole-file radius of 79 files because its vocabulary and scope were larger; the current census strictly follows the four signals specified by the gate criteria                                                               |
| Characterization / strong signal | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                                                                | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the census's authority                                                                                                                                                                     |
| Weak assertions                  | 473 (14%)                     | See the TSV “Assertion Summary” column                                                                                                                      | The counting unit differs: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas the current census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                  |

## Summary of the 0.6-19 Conclusions (Historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2403
   tests were classified as “clause/Keep.” The sample measured a 50% miscitation rate (95% interval
   35%–65%). “Having a citation” and “having a citation that supports the assertions” are different
   things, but the old criterion treated them as equivalent. (The sample audit was deprecated and
   deleted in 0.6-19; its conclusion is retained. See “Deprecation of the Sample Audit” below for
   the reason for deletion.)
2. **After tightening, approximately 1202 tests genuinely had clause support** (range 846–1557). The
   rest either require verification through the Pending-verification process or should be classified
   through the history gate/proof gate.
3. **The retirement surface was unrelated to clause miscitation**: the 136 candidates had no clause
   support (no assertions/weak assertions). The first batch retired 21 tests, the second batch
   retired 11, generator corrections added 1, the third batch removed 2, the 0.6-15 criterion
   correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth
   batch removed 1353 under the mechanical rule “for the same symbol and result category, keep only
   the strongest test,” reducing the candidate count to 61. The fifth batch's retirements by gate
   were: clause 902 · pending judgment 428 · proof 23 · history 0 · neither 0—**not a single
   history-gate test or zero-assertion test was removed**.
4. **The history gate was the largest legitimate source of “Keep” classifications** (313 tests): it
   demonstrates that “pinning down a real incident” is more reliable than “copying a sentence from
   an RFC.”

## First Retirement Batch (Executed on 2026-11-06)

**First batch: of 26 assertion-free tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (single-directory cluster; criterion = all **three gates fail** according
to Part Seven of coding-rules: no clause gate, no history gate, and no assertions in the body). The
per-test decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21 deleted /
5 kept). This page does not repeat the reasons; it records only the execution results.

- **21 tests retired** (2 in `normalizer.rs` + 19 in `reducer.rs`): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 tests kept** (the decision table could not identify replacement coverage, so they were kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed on 2026-11-06)

**Second batch: of 18 weak-assertion tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11 were
retired and 7 were kept** (single-directory cluster = the Pratt prefix-parsing module; criterion =
all **three gates fail** according to Part Seven of coding-rules: no clause gate, no history gate,
and the body contains only weak assertions such as `is_some()` / `is_none()`—it does not pin down
binding power or the parsing result).

The difference between this batch and the first batch must be stated clearly: these tests **do
contain assertions** and are not empty tests. The reason for retirement is “all three gates fail +
zero criterion delta,” not “no assertions.” Every test selected for deletion identifies a
**unit-level replacement test in the same module** by name.

- **11 tests retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every test follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 tests kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`. The per-test reasons are recorded in the commit message (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the only
  **unit-level** observation points for their corresponding facts, and the repository contains no
  second unit test that observes them), and **the history gate applies** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncates a function body when a literal contains braces — fixed.**

The old implementation obtained the function body by balancing braces without distinguishing real
code from braces in string/character literals or comments. Rust source code commonly contains
expressions such as `tokenize("{")`, which skewed the balance and truncated the function body. The
body of `test_prefix_info_lbrace` was once truncated to the end of the file, so the “Assertion
Summary” collected the rest of the file (`matchesx11 assertx24 …`) and the test was placed in the
“Pending judgment” bucket rather than the “Retirement candidate” bucket—**a bucketing error**.

Fix: add `mask_noncode` to replace the contents of string literals / character literals / line
comments / block comments (including nested ones) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces before balancing braces. Newlines are preserved as-is, so line numbers and
line counts do not change. **The mask is used only to locate function-body boundaries**; assertion
statistics and the history gate still read the original source, and the criteria themselves were not
relaxed. `--selftest` now includes four cases (paired and unpaired braces in ordinary strings,
braces in raw strings and block comments, and braces in character literals), each followed by a
sentinel test. The old implementation obtained the wrong boundary in all four cases; the new
implementation obtains the correct boundary in all four.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** for every test in
every file (old implementation balanced braces directly; new implementation balances after masking).
Any test whose boundaries differ is affected. Of 3413 repository-wide tests, the old implementation
obtained the wrong boundary for **11**:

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

Of the other 9, **8 affected only the “Assertion Summary” column** (their buckets did not change),
while **1 did not even change its summary** (`test_fstring_close_brace_escape_preserved_raw`: the
old implementation omitted the closing `}` line, and that line contained no assertion keywords). The
eight summary changes are listed individually in the commit message.

| Test Name                   | File                                          | Old Bucket                          | New Bucket                                  | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and function body contain neither a § section number nor issue/regression/defect/incident wording ⇒ neither the clause gate nor the history gate applies, and the body contains only a weak assertion such as `is_some()` ⇒ Retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                  |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file and swallowed wording containing “regression / defect / incident,” incorrectly matching the history gate; the real function body contains no such wording ⇒ the history gate no longer applies; the file header contains verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches, but the citation has not been confirmed by the sample audit ⇒ Pending verification |

The distribution changed accordingly: clause 1713 → 1714 · history 314 → 313 · Keep 776 → 775 ·
Pending verification 2121 → 2122 · Pending judgment 412 → 411 · Retirement candidate 104 → 105.
**The repository-wide `#[test]` count remained unchanged (3413)**—this round changed only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed on 2026-11-07)

**Third batch: of 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired
and 3 were kept.** (Single-directory cluster = the `middle::passes::codegen` module under test;
criterion = all **three gates fail** according to Part Seven of coding-rules.)

This batch continues the **retention policy** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests
operate at the process-boundary layer and cannot replace a unit observation point.

- **2 tests retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that “the `execute_module` entry
    path returns non-Void,” but the body never observes the return value from `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    function body is a pure duplicate ⇒ zero criterion delta. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strictly
    stronger coverage: a positive lookup (`lookup("a").is_some()`), a negative lookup
    (`lookup("b").is_none()`), the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical in shape to the inline `Symbol` in this
    test). Looking up a name that was never inserted and looking up a name after it was popped
    follow the same path in `SymbolScopeManager::lookup` (each layer calls `scope.get(name)`,
    returning `None` when not found) ⇒ this test contributes zero delta. Replacement coverage =
    `test_scope_nesting`.
- **3 tests kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that
    “executes directly without serialization” (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the `id > 255`
    rejection branch in `OperandResolver::to_reg` (the bytecode layer has separate overflow checks
    and does not cover this function; no second test in the repository causes `to_reg` to go out of
    range). `is_err()` is a discriminating assertion (removing the guard would make the test fail),
    not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Exposed by This Batch (**Fixed in 0.6-15**, see “Generator Criterion Correction” below)

The census's “delegated assertion” recognition pattern `\b(assert|check)[A-Za-z_]*\s*\(` **does not
match helpers whose names contain digits**: `[A-Za-z_]*` does not include digits, so calls such as
`assert_slot_is_42(&interp)` are **not recognized as assertions**— 2 of the 5 candidates in this
batch were consequently misclassified as having no assertions in their bodies.

After manually reviewing all 15 repository-wide “Neither passes” entries (broadening helper names to
include digits and additionally recognizing the `match` + `panic!` form), **4 actually contained
assertions**—3 used the numeric helper names above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but the test does in fact assert). The remaining 11 truly
contained no assertions.

**Applying the machine's “Neither passes” result directly to those 4 would have deleted tests that
contain criteria**—the manual per-test review in this batch prevented that. The generator-side fix
is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **does not delete any tests** (the repository-wide `#[test]` count remains 3411);
it changes only how the generator recognizes whether a test body contains assertions.

### What Was Fixed

1. **Digits were allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so any test containing such a call
   was treated as having no assertions in its body.
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written inside one of the match arms, so no `assert!` macro is visible lexically
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but existing code contains this
   form). Recognition method: scan the expression after the `match` keyword to the opening `{`,
   determine the end of the block by **brace balancing**, and treat the form as an assertion only if
   `panic!(` occurs within the block. **The decision is made on masked lines**—braces in strings and
   comments do not participate in balancing, and `panic!` in a comment is not treated as an
   assertion.

### Bucketing Differences: 3 (Both the Gate and Disposition Changed)

| Test Name                                           | File                                           | Old Bucket                            | New Bucket                          | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern did not match it; it is now recognized as an assertion                                                                                       |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization round-trip test)                                                                                                                                                                                                            |

Another **77 entries changed only the “Assertion Summary” column** (the gate and disposition did not
change): most gained `match_panicxN` in the summary (the body contains a `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs` and 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “Neither passes” tier**: this tier is the machine's **certain
verdict** (there are no assertions in the body), and its criterion is a hard requirement; a
“Retirement candidate” is only a pool awaiting manual review, so the size of that pool is not a
verdict. All other buckets, including the weak-assertion pool, continue to use the original
criteria. Results: gates Neither passes 14 → 11 · Pending judgment 923 → 926; dispositions
Retirement candidate 103 → 100 · Pending judgment 411 → 414.

### Existing “Neither Passes” Entries: 11; Per-Test Review Conclusions

After manually reviewing all 11 repository-wide “Neither passes” entries against the original
source, **all 11 truly contain no assertions** (no `assert*` / `check*` helpers, no `match` +
`panic!` form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                       | Review Conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, guaranteeing only that it does not crash                               | Truly no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                    | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them                | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                               | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                         | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                                | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                        | Truly no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                  | Truly no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                            | Truly no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl instances and discards them (inside the wasm32 cfg gate)                    | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is merely a type annotation | Truly no assertions                                      |

Five of these (`test_normalizer_context` and the 4 tests in reducer.rs) were classified as “Keep” in
the 0.6-11a decision table because it could **not identify replacement coverage**; the conclusions
of this review are consistent with that decision.

### Reverse Sample: Did the Relaxation Go Too Far?

Five of the 88 entries newly recognized as assertions were sampled using a fixed seed (20261107) and
read in their original form to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertions in the Original Source                                                                                                            |
| ----------------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching match arm; `panic!("Expected AssocType")` if it does not match                                        |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type; `panic!("不是 Dynamic 变体…")` if it does not match                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert a concrete value or variant (replacing the implementation with another correct path
would make them fail)—**the relaxation did not go too far**. Reverse controls were also added to
`--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment, must **not** be
recognized as assertions.

### The Criteria Have Teeth (a Developmental Proof)

When the generator is reverted to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **fail**, and the exit code
is 1. The new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the entire state.

## Fourth Retirement Batch (Executed on 2026-11-07)

**Fourth batch: of 10 retirement candidates in the directory cluster `src/backends/interpreter/`
(the interpreter backend's test directories), 1 was retired and 9 were kept** (single-directory
cluster; three files were read together before deciding: `tests/bytecode_load.rs` with 4 tests ·
`tests/weak.rs` with 2 tests · `executor/tests/debug.rs` with 4 tests). The criterion is the **three
gates** in Part Seven of coding-rules; the retention policy is “a unit-level observation point can
only be replaced by another unit test; corpus/integration tests operate at the process-boundary
layer.” **A deletion must identify a specific replacement test by name; if none can be identified or
the test cannot be understood, it is classified as “Keep.”**

- **1 test retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one step, then obtain
  `capture_stack`) and makes **strictly stronger** assertions: it asserts that the stack is nonempty
  and that `stack[0].function_name == "main"` (pinning the top-of-stack position), whereas the
  listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion delta.
- **9 tests kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`. After reading each test in its
  original form, each is the **only unit observation point** for some property (the distinct
  magic-number/version branches during loading, the YXBC routing layer, the Some/None sides of Weak,
  stepping with no frames, the stack pop in step_out, and running to completion with an empty
  stack). No unit test capable of replacing them can be identified ⇒ they are kept under the hard
  requirement. The per-test rationale is recorded in the commit message (the decision table is not
  included on this page).
- **Numbers**: repository-wide `#[test]` 3409 → 3408; 1 test selected for deletion = `git diff`
  counted 1 `-#[test]` line and 0 `+#[test]` lines; the dominant test
  `test_capture_stack_during_execution` passed independently. Census: Retirement candidate 99 → 98 ·
  Pending judgment 925 → 924 · clause 1713 · history 313 · proof 447 · Neither passes 11 · Pending
  verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed on 2026-11-07)

**Fifth batch: mechanically retired 1353 unit tests under the rule “for the same symbol and result
category, keep only the strongest test”** (only unit tests under `src/**/tests/**` were changed; not
a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-test argument)**:
  - Tested symbol = a repository-internal symbol called by the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by repository-internal path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only `ok` / only `err` / only `should_panic`.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or `match` + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when tests in a group are equally strong,
    keep the first one in the file.
  - If one test asserts multiple categories (and the primary category cannot be determined), **keep
    it** rather than guessing.
- **Three exceptions (not a single test was removed)**: ① the name or comment names `issue #` /
  regression / defect / incident (history gate); ② a symbol has only one test (deleting it would
  leave no unit observation point); ③ the test has `#[should_panic]` and is the symbol's only
  `should_panic` case. The 313 history-gate tests and the 11 “Neither passes” tests had **0
  retirements**.
- **Numbers**: repository-wide `#[test]` 3408 → 2055; 1353 tests selected for deletion = `git diff`
  counted 1353 `-#[test]` lines and 0 `+#[test]` lines. Census (by gate, current values after the
  0.6-19 sample audit was deprecated): clause 808 · history 313 · proof 424 · Pending judgment 499 ·
  Neither passes 11. Census (by disposition, current values): Keep 737 · Pending verification 1054 ·
  Pending judgment 203 · Retirement candidate 61. The retirements in this batch by gate were: clause
  902 · Pending judgment 428 · proof 23 (0.6-19 reclassified 9 “audit-confirmed genuine support”
  entries as Pending verification, so the current gate/disposition values differ from those at the
  fifth batch's original close).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became unused, and struct fields that became obsolete were removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two categories of out-of-bounds deletions that require a record**: 29 tests that the census
  originally classified as “Keep” were nevertheless deleted by this batch's rule—23 status-quo
  anchors (names containing unchanged/anchor/guard/preserve/baseline, many of which were false
  matches on **domain terms** such as “guard” or “preserves,” for example
  `test_while_guard_scope_balanced`) and 6 audit-confirmed clauses with genuine support. This batch
  followed the closed list of exceptions specified by the gate criteria and did not add separate
  protection for these two categories; to restore them, fill them back in according to the
  Keep/deletion comparison table on this page.
- **Failure and deprecation of the sample audit**: the 40-case sample was drawn from the test pool
  using a fixed seed. After the fifth batch retired tests, 38 entries in the original sample no
  longer existed, so the audit's `--check` always reported “38 missing, 38 extra.” The sample audit
  was deprecated and deleted in 0.6-19 (the script, data file, and generator dependencies were
  removed together); see “Deprecation of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed on 2026-11-26)

**Sixth batch: the mechanism rollback from the 4.9.9 narrowing round—28 tests whose mechanisms were
deleted were retired, while 4 prohibition criteria had never been admitted to the baseline.** This
batch did not use the three gates to decide “whether the tests should be kept.” Instead, the
mechanisms under test were **rolled back as a whole**: criteria written during the first six rounds
of 4.9.9 for downstream ambiguity mechanisms (candidate-provider priority / candidate-signature
comparison / owner-compatibility inference / IR-side named-argument fallback / the E5006 prohibition
at the import-name resolution point) were retired along with the mechanisms themselves—the
mechanisms no longer exist, so the tests no longer have a subject under test. These deletions are
registered as a “batch” under coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained tests pin down the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit and was included in
    neither the parent commit nor the admitted table for that version. After the prohibition was
    withdrawn, there was no subject under test, so this batch does not decrement the admitted table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the candidate-injection surface for alias imports was rolled back, so the fixture's
    behavior no longer holds); the same-name corpus differential-baseline entry was deleted in the
    same batch. The baseline counts are stated separately: **relative to direct parent `ac810e97`,
    405 → 404 lines** (the intermediate state had contained this fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 basic fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained tests = **history gate** (they pin a real defect registered
  in 4.9.9: a cross-unit named argument cannot obtain the declaration-time parameter name, and
  `E1014 available` is empty). Among the 28 retired tests, most of the newly added
  downstream-mechanism criteria from the first six rounds had matched the history gate, but the
  reason for deletion in this batch **is not** the three gates—it is that the mechanisms under test
  were rolled back.
- **Replacement coverage**: cross-unit named arguments using bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver tests + 5 integration tests) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax and is a
  defensive guard, so its unit test prevents accidental deletion).
- **Numbers** (after this batch was regenerated): repository-wide `#[test]` 2680 / 334 files; the
  previous admitted table had 2688 entries → the current tree has 2680 entries (−8); 1 entry exists
  in the current tree but not the old table, 9 entries exist in the old table but not the current
  tree, and 0 rows had their content recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back as a whole.

## Deprecation of the Sample Audit (0.6-19)

**Rationale**: the sample audit (0.6-10) measured the “true support rate” of clause citations.
However, after 0.6-18, the retention rule no longer examines citations (it changed to “for the same
symbol and result category, keep only the strongest test,” reducing the test pool from 3408 to
2055). Of the original 40 samples, 38 no longer existed, so the audit's `--check` always reported
“38 missing, 38 extra.” Retaining it would only produce a continuous alarm. It was therefore
**deprecated and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the 40
samples with a fixed seed) and its JSON data file (40 per-test decisions and rationales).

**Generator dependency removed in sync**: the generator previously read that JSON and classified
“audit-confirmed genuine support” as “clause gate + Keep.” That branch was removed—**clause
citations no longer have an “audit-confirmed” tier** and always fall under “Clause / Pending
verification.”

**Distribution changes** (not one of the repository-wide 2055 `#[test]` entries was changed; the TSV
was regenerated): Keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuinely
supported moved back to Pending verification); Pending verification 1045 → 1054; by gate: clause 811
→ 808, Pending judgment 496 → 499 (all others unchanged: history 313 · proof 424 · Neither passes
11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back as a whole.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recalculate and overwrite the TSV (two runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical classification. Its boundaries are stated faithfully below:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as having “no assertions”—the first batch of 26 tests (21 retired / 5 kept) and
  second batch of 18 tests (11 retired / 7 kept) were manually reviewed function by function.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/character literals and comments can skew the balance and
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated to the end of the file, so the “Assertion Summary” collected the rest of the file
  and placed it in the “Pending judgment” bucket rather than the “Retirement candidate” bucket. The
  generator now masks non-code regions (string/character literals / line comments / block comments /
  raw strings) before balancing; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and any test containing such a
  call was misclassified as having no assertions in its body. At the time, 4 of the repository's 15
  “Neither passes” entries actually contained assertions (3 numeric helper names + 1 `match` +
  `panic!` form). The name portion has now been broadened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: every test that fails both of the first two gates is
  classified only as “Pending judgment” or “Retirement candidate”; the generator never declares that
  it “should be deleted.”
- **No deduplication across files**: completely duplicate tests are not identified in this table
  (0.6-2 measured that they were only 1% and therefore did not constitute a retirement surface).
- **Every clause citation is pending verification**: a verifiable section number in the file header
  only means that the test “maps to an identifiable clause”; it does not mean that the citation
  supports the assertions. The machine does not judge whether it does, so even a clause-gate match
  is classified only as “Pending verification” and must be verified by a human before it can be
  kept.

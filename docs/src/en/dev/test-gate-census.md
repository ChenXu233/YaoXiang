---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clauses / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a repeatable item-by-item decision
table. The clause-gate sample audit (40 entries) once measured the proportion of tests that “cited a
clause but whose assertions were not supported by it” and, on that basis, **tightened the
criteria**. That audit was repealed and deleted in 0.6-19. **This page and the generator itself are
read-only and do not modify tests**; test retirement is performed in batches (one commit per batch,
each revertible wholesale with `git revert`), and execution results are recorded in the
batch-retirement subsections and commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                              |
| ----------------------------------- | ------------------------------------------------------------------------------------ |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (2861 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                          |

## Definitions

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root-package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **2861** (357 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Meaning of a hit                                                   |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | A **verifiable entry** appears within the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are inspected together with their parent `mod.rs`                                                                                                                                                                                                                                  | The test corresponds to a clause that can be identified explicitly |
| Incident-history gate             | The test body, function doc comment, or **file header** (for example, `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                                                    | The test pins an incident that has actually occurred               |
| Proof gate                        | **The machine cannot adjudicate this** (“If it were replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, every test that passes neither of the first two gates is classified as “pending adjudication,” never automatically as “fails both”; the sole exception is a test whose body contains **no assertions at all** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned     |

Rationale for tightening: the 0.6-9 clause gate only required the file header to **contain
`§`/`RFC`/`SPEC`**, resulting in 2403 tests classified as “clause / retain.” The 40-entry stratified
sample measured in 0.6-10 found that **half of the citations did not support the assertions**
(mis-citation rate 50%, 95% interval 35%–65%)—this measurement was the **direct reason for
abandoning “retain based on a single citation.”** After tightening, only section-number forms are
accepted, and **having a citation still does not mean that the citation supports the test**—all
clause references go no further than “pending verification.” (The sample audit was repealed and
deleted in 0.6-19: as the test pool shrank through retirement, 38 entries in the original sample no
longer existed, and `--check` consistently reported “missing 38 entries, extra 38 entries.” The
conclusion is retained, but the audit artifact is no longer maintained.)

Rationale for the file-header radius: this repository’s convention is to put “regression background:
issue #N” in the file header rather than repeat it in every test comment. Looking only at each
test’s own comments would miss the history of the entire file (measured result: the test’s own
radius yields 7 entries, while the file-header radius yields 291).

### Categories That Are Never Retired

The following tests are **always retained** and never enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavior-criterion
  surfaces);
- Tests under `tests/integration/**`, plus `tests/formatter_integration.rs` and
  `tests/yx_runner*.rs` (spec-shaped and crossing the process boundary);
- Tests whose names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`, which serve
  as current-state anchors.

### Meaning of Each Disposition

| Disposition          | Meaning                                                                                                                                                                                                         |
| -------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Retain               | Only two grounds: an incident-history gate hit, or the proof gate (a spec-shaped criterion surface / current-state anchor name)                                                                                 |
| Pending verification | The test cites a clause (with a section number, or by citing an entire RFC without a section number), but the citation has not been manually confirmed—it must be verified by a human before it can be retained |
| Retirement candidate | Both gates fail, and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                                           |
| Pending adjudication | Both gates fail, but the test has strong assertions; the machine reaches no conclusion                                                                                                                          |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display semantics and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                    | Count    |
| ----------------------------------------------------------------------- | -------- |
| Clause (has a verifiable entry)                                         | 1069     |
| Incident history                                                        | 630      |
| Proof (spec-shaped criterion surface / current-state anchor)            | 585      |
| Pending adjudication (fails both gates; proof gate awaits human review) | 571      |
| Fails both (no assertions anywhere in the body)                         | 6        |
| **Total**                                                               | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Retain               | **1215** | 737 (+478)                        |
| Pending verification | 1350     | 1054 (+296)                       |
| Pending adjudication | 237      | 203 (+34)                         |
| Retirement candidate | 59       | 61 (−2)                           |
| **Total**            | **2861** | 2055 (+806)                       |

Composition of the retained tests: 1215 = 585 through the proof gate (526 spec-shaped criterion
surfaces + 59 current-state anchors) + 630 through the incident-history gate. File-level scope: of
357 test files, the **clause gate covers 128**.

Regeneration reconciliation (after the 4.9.11 type-representation convergence): relative to the
pre-4.9.11 committed table (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards, 4
genuine hkt criteria, and P3 criteria such as phantom arguments, conflict sets, and ignored fields),
and 0 were removed; renamed tests are recalculated under their new names. There are 2830 rows, with
every key recorded in the TSV.

The latest full regeneration (after the 4.9.11 type-representation convergence) produced 2830 rows,
consistent key-for-key with the current tree (`--check` exits with code 0).

### Two Changes in Definitions at the 0.6-19 Tightening Point

1. **Composition of retained tests**: 737 = 424 through the proof gate (390 spec-shaped criterion
   surfaces + 34 current-state anchors) + 313 through the incident-history gate. Of the original
   2897, the 2121 tests that had been “retained based on a single citation” are now pending
   verification. After the 0.6-19 repeal of the sample audit, the 9 tests previously retained
   because the audit “confirmed genuine support” also moved to pending verification—clause citations
   no longer have an “audit-confirmed” tier.
2. **Incident-history gate 47 → 313**: these are not new incidents, but **label reassignments**. In
   0.6-9, a test that hit both the clause and incident-history gates was recorded under the clause
   gate. After tightening, a clause no longer automatically meant “retain,” so the incident-history
   gate had to catch these tests, and their counts were folded into that gate. The total number
   retained was therefore unaffected (these tests were also retained in 0.6-9).

At that point, of 285 test files, **136** had a verifiable section number in the file header (the
old 0.6-9 criterion counted 221).

## Reconciliation Between 0.6-19 and the 0.6-2 Survey

The 0.6-2 survey figures are the first comparison baseline. The reasons for each difference are
listed below:

| Item                            | 0.6-2 Survey                  | Current                                                                                                                                     | Reason for Difference                                                                                                                                                                                                                                                                     |
| ------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                                                        | 2 tests were added after 0.6-2 (check-semantics regression tests for E3005 and E3022), followed by deletion of 21 assertionless tests in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1353 in the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                                                         | 11 entire files were retired in the fifth batch                                                                                                                                                                                                                                           |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 by item                                                                                                     | The criterion was tightened from “the term appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and the repeal of the sample audit in 0.6-19 moved another 9 entries from “retain” to pending verification          |
| Incident-history signal         | 442 entries / 148 files       | 313 entries within the gate; three radii: 7 in the test itself / 291 in the file header (38 files) / 1218 across the entire file (79 files) | The 148 files in the 0.6-2 survey covered a broader scope than the current 79-file whole-file radius and used a broader vocabulary; the current census strictly uses the four criterion-surface signals                                                                                   |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                                                  | Characterization is not one of the three gates; including it in a retirement conclusion would exceed the gate’s authority                                                                                                                                                                 |
| Weak assertions                 | 473 (14%)                     | See the TSV’s “Assertion Summary” column                                                                                                    | The counting unit differs: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas the current census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                              |

## Summary of the 0.6-19 Findings (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2403
   entries were classified as “clause / retain,” but the sample audit measured a 50% mis-citation
   rate (95% interval 35%–65%)—“a citation” and “a citation that supports the assertions” are
   different things, and the old definition treated the former as the latter. (The sample audit was
   repealed and deleted in 0.6-19; the conclusion is retained. See “Sample Audit Repeal” below for
   the reason for deletion.)
2. **After tightening, approximately 1202 entries genuinely had clause support** (range 846–1557);
   the remainder either need pending verification or should have been adjudicated through the
   incident-history/proof gates in the first place.
3. **The retirement surface is unrelated to clause mis-citation**: the 136 candidates had no
   assertions or only weak assertions; 21 were retired in the first batch and 11 in the second; a
   generator correction added 1, the third batch removed 2, the 0.6-15 criterion correction removed
   3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth batch removed 1353
   using the mechanical rule “for the same symbol and result category, retain only the strongest
   test,” leaving 61 candidates. Fifth-batch retirement by gate: 902 clause + 428 pending
   adjudication + 23 proof + 0 incident history + 0 fails both—**not a single test in the
   incident-history gate or zero-assertion line was removed**.
4. **The incident-history gate is the largest legitimate source of retained tests** (313 entries):
   it demonstrates that “pinning a real incident” is more reliable than “copying a sentence from an
   RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: of the 26 assertionless tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 retained** (a single directory cluster; criterion = **all three gates in Part Seven of
coding-rules fail**: no clause gate hit, no incident-history gate hit, and no assertions anywhere in
the body). The item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a decision
table (21 deletions / 5 retentions). This page does not repeat the reasons and records only the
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
- **5 retained** (the decision table could not identify replacement coverage, so they were retained
  as required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back wholesale.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: of the 18 weak-assertion tests in `src/frontend/core/parser/pratt/tests/nud.rs`, 11
were retired and 7 retained** (a single directory cluster = the Pratt prefix-parsing module;
criterion = **all three gates in Part Seven of coding-rules fail**: no clause gate hit, no
incident-history gate hit, and the body contains only weak assertions such as `is_some()` /
`is_none()`—neither binding power nor the parse result is pinned).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion
increment,” not “no assertions.” Every test selected for deletion identifies a **unit-level
replacement test in the same module** by name.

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
- **7 retained**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the item-by-item reasons (task 0.6, second
  test-retirement batch). There are two categories of retention reason: **the proof gate applies**
  (the first three, together with `test_prefix_info_at` and `test_prefix_info_eof`, are the sole
  unit-level observation points for the corresponding facts, and no second unit test in the
  repository observes them), and **the incident-history gate applies** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back wholesale.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies when they encountered braces in literals — fixed.**

The old implementation located function bodies by balancing braces and did not distinguish real code
from braces in string/character literals or comments. Expressions such as `tokenize("{")` are common
in Rust source, so the balance was thrown off and the function body was truncated. The body of
`test_prefix_info_lbrace` was once truncated at the end of the file, causing the “Assertion Summary”
to include the rest of the file (`matchesx11 assertx24 …`) and the test to be placed in the “pending
adjudication” bin rather than the “retirement candidate” bin—**an incorrect classification**.

Fix: add `mask_noncode` to replace the contents of string literals, character literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, as are line numbers and line counts), then balance
the braces. **The mask is used only to locate function-body boundaries**; assertion statistics and
the incident-history gate still read the original source, and the criterion itself has not been
relaxed. Four cases were added to `--selftest` (paired and unpaired braces in ordinary strings,
braces in raw strings and block comments, and braces in character literals), each followed by a
sentinel test—the old implementation extracted the wrong boundary for all 4 cases, while the new
implementation gets all of them right.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (old implementation: direct brace balancing; new implementation: balancing after
masking). Any test whose boundaries differ is affected. Of 3413 tests in the repository, the old
implementation extracted the wrong boundary for **11**:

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

### Classification-Bin Differences Before and After the Fix: 2

Of the other 9, **8 affected only the “Assertion Summary” column** (their classification did not
change), while **1 did not even change the summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contained no assertion token). The 8 summary changes are itemized in the commit message.

| Test Name                   | File                                          | Old Bin                                     | New Bin                                         | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the body contains a `§` section number or an issue/regression/defect/incident reference ⇒ both the clause and incident-history gates fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                          |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Retain                   | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” falsely satisfying the incident-history gate; the real function body contains no such text ⇒ the incident-history gate no longer applies; the file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but it was not confirmed by the sample audit ⇒ pending verification |

The distribution changed accordingly: Clause 1713 → 1714 · Incident history 314 → 313 · Retain 776 →
775 · Pending verification 2121 → 2122 · Pending adjudication 412 → 411 · Retirement candidate 104
→ 105. **The repository-wide `#[test]` count did not change (3413)**—this round changed only the
implementation of the criterion, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: the 5 retirement candidates under `src/middle/passes/codegen/tests/` were adjudicated
item by item; 2 were retired and 3 retained.** (a single directory cluster = the tested module
`middle::passes::codegen`; criterion = **all three gates in Part Seven of coding-rules fail**.)

This batch retains the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests
operate at the process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **verbatim
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments and the function name): both consist of `run_fixture()` + `assert_slot_is_42(&interp)`.
    Its doc comment claims to verify that “the `execute_module` entry path returns non-Void,” but
    the body never observes the return value from `execute_module` (`run_fixture` discards it with
    `.expect(...)`)— the claimed intent was never implemented, and the function body is a pure
    duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” follow
    the same path in `SymbolScopeManager::lookup` (walk each layer with `scope.get(name)`; if not
    found, return `None`) ⇒ this test adds zero coverage. Replacement coverage =
    `test_scope_nesting`.
- **3 retained**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that
    “bypasses serialization and connects directly to execution” (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit observation point for the `id > 255`
    rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own independent
    overflow check and does not cover this function; no second test in the repository pushes
    `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard would turn
    the test red), not merely proof that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back wholesale.

### A Census Blind Spot Discovered in This Batch (**Fixed in 0.6-15**, See “Generator Criterion Correction” Below)

The census’s “delegated assertion” recognition pattern `\b(assert|check)[A-Za-z_]*\s*\(` could not
match helpers whose names contain digits: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion— 2 of the 5 candidates in this batch
were consequently misclassified as “no assertions anywhere in the body.”

After reviewing all 15 “fails both” entries item by item (widening helper names to include digits
and additionally recognizing the `match` + `panic!` form), **4 actually contained assertions**—3
used the numeric helper above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The remaining 11 genuinely contain no
assertions.

**Taking these 4 entries directly from the machine’s “fails both” classification would have wrongly
deleted tests with criteria**—item-by-item human review in this batch prevented that; the
generator-side fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411); it
changes only how the generator recognizes whether a test body contains assertions.

### What Was Fixed

1. **Digits are now allowed in delegated-assertion names**: `\b(assert|check)[A-Za-z_]*\s*\(` →
   `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could not match helper names such as
   `assert_slot_is_42(&interp)`, so tests containing such calls were treated as “having no
   assertions anywhere in the body.”
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in an arm, and lexically no `assert!` macro is visible (test-specification
   rule 6.1 requires `assert!(matches!(...))`, but existing code uses this form). Recognition
   method: the block opened by the first `{` after the `match` keyword (while scanning the
   expression), with the block boundary determined by **brace balancing**. The block must contain
   `panic!(` to qualify. **This determination is performed on masked lines**— braces in strings and
   comments do not participate in balancing, and `panic!` in comments is not treated as an
   assertion.

### Classification-Bin Differences: 3 (Gate and Disposition Changed)

| Test Name                                           | File                                           | Old Bin                           | New Bin                                     | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | --------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails both / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails both / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                     |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails both / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip test)                                                                                                                                                                                                            |

Another **77 entries changed only the “Assertion Summary” column** (their gate and disposition did
not change): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs` and 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the “fails both” tier**: this tier is the machine’s **high-confidence
verdict** (there are no assertions anywhere in the body), and its criterion is a hard requirement;
“retirement candidate” is only a pool awaiting manual review, and the size of that pool is not a
verdict. Therefore, all other bins, including the weak-assertion pool, retain their original
criteria. Results: Gates—fails both 14 → 11 · pending adjudication 923 → 926;
Dispositions—retirement candidate 103 → 100 · pending adjudication 411 → 414.

### Existing “Fails Both” Entries: 11 Item-by-Item Review Conclusions

After reading the source of all 11 repository-wide “fails both” entries item by item, **all 11
genuinely contain no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                        |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | -------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 `.expect(...)` calls, which only guarantee that it does not crash                             | Truly no assertions (only proves that it does not panic) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Truly no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Truly no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                      |

Of these, 5 (`test_normalizer_context` and the 4 in reducer.rs) were retained in the 0.6-11a
decision table because **no replacement coverage could be identified**; this review reaches the same
conclusion.

### Reverse Sample: Did the Relaxation Go Too Far?

From the 88 entries newly recognized as assertions, 5 were sampled with the fixed seed (20261107)
and their source was read to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertion in the Source                                                                                                                        |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matched arm; `panic!("Expected AssocType")` if it does not match                                                 |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matched arm; `panic!("expected InvalidPackage, got …")` if it does not match                     |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing the constraint type in the matched arm; `panic!("不是 Dynamic 变体…")` if it does not match                          |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matched arm; `panic!("Expected TokensDelta variant")` if it does not match                           |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` checks in the matched arm validate the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would turn them red)—**the relaxation did not go too far**. Negative controls were also added
to `--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither may
be recognized as an assertion.

### The Criterion Has Teeth (Developmental Proof)

Revert the generator to the old implementation (`HELPER_RE` without digits + recognition of
`match` + `panic!` disabled), and all the newly added `--selftest` cases **turn red**, with exit
code 1; the new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores both
wholesale.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 retirement candidates in the directory cluster `src/backends/interpreter/`
(the interpreter-backend test directories), 1 was retired and 9 retained** (a single directory
cluster; three files were read in one pass: 4 in `tests/bytecode_load.rs` · 2 in `tests/weak.rs` · 4
in `executor/tests/debug.rs`). Criterion = the **three gates** in Part Seven of coding-rules;
retention criterion = “a unit-level observation point can only be replaced by another unit test;
corpus/integration tests operate at the process-boundary layer”; **deletion must identify a specific
replacement test by name; if no replacement can be identified, or the test cannot be understood,
retain it**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step, then
  obtain `capture_stack`) and makes **strictly stronger** assertions: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position), whereas
  the listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 retained**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one, they are each
  the **sole unit observation point** for some property (the distinct magic-number/version branches
  for loading, the YXBC routing layer, both sides of Weak’s Some/None, stepping with no frame,
  step_out popping the stack, and running to completion with an empty stack). No unit test that
  could replace them could be identified ⇒ retained as required. The item-by-item rationale is in
  the commit message (the decision table is not included in this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` as 1
  line and `+#[test]` as 0 lines; the dominating test `test_capture_stack_during_execution` passes
  independently. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 · Clause 1713
  · incident history 313 · proof 447 · fails both 11 · pending verification 2121 · retain 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back wholesale.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: bulk retirement of 1353 unit tests using the mechanical rule “for the same symbol and
result category, retain only the strongest test”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without item-by-item justification)**: for the same tested symbol +
  the same assertion-result category, retain only the test with the strongest assertion and delete
  the rest.
  - Tested symbol = a repository symbol called in the test body (including one level propagated
    through a helper function in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by repository path and are
    not merged across modules based on bare names.
  - Result category = a concrete value / a particular error code (E code) / a particular variant
    match / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when tests in the same group are equally
    strong, retain the first one in the file.
  - When a test asserts multiple categories (and the primary category cannot be determined),
    **retain it**; do not guess.
- **Three exceptions (not a single test was removed under them)**: ① the name or comment names
  `issue #` / regression / defect / incident (the incident-history gate); ② a symbol has only one
  test (deleting it would leave the symbol without a unit observation point); ③ `#[should_panic]` is
  the symbol’s only should_panic test. The 313 incident-history entries and 11 “fails both” entries
  had **0 retirements**.
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  as 1353 lines and `+#[test]` as 0 lines. Census by gate (current values after the 0.6-19 repeal of
  the sample audit): Clause 808 · incident history 313 · proof 424 · pending adjudication 499 ·
  fails both 11. Census by disposition (current values): retain 737 · pending verification 1054 ·
  pending adjudication 203 · retirement candidate 61. Fifth-batch retirement by gate: Clause 902 ·
  pending adjudication 428 · proof 23 (the current values by gate and disposition differ from those
  when the fifth batch closed because 0.6-19 moved 9 entries previously classified as “audit
  confirmed genuine support” to pending verification).
- **Cleanup associated with deletions**: helper functions used only by deleted tests, imports
  invalidated by those deletions, and no-longer-used struct fields were removed together
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 tests that the census originally
  classified as “retain” were still deleted by this batch’s rule—23 current-state anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which are false hits caused by domain
  terms such as “guard” and “preserves,” for example `test_while_guard_scope_balanced`) and 6 tests
  whose clauses were confirmed by the audit to provide genuine support. This batch followed the
  closed three-item exception list on the card and did not provide additional protection for these
  two categories; to restore them, fill them back according to the retain/delete correspondence
  table in this page.
- **Failure and repeal of the sample audit**: the 40-entry sample was drawn from the test pool with
  a fixed seed, and after the fifth-batch retirement, 38 entries in the original sample no longer
  existed, so the audit’s `--check` consistently reported “missing 38 entries, extra 38 entries.”
  The sample audit was repealed and deleted in 0.6-19 (the scripts, data file, and the generator’s
  dependency on them were all removed); see “Sample Audit Repeal” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back wholesale.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: rollback of the mechanisms from the 4.9.9 narrowing round—28 tests deleted along with
their mechanisms were retired, while another 4 prohibition criteria had never been committed.** This
batch does not use the three gates to decide whether tests should be retained. Instead, the
mechanisms under test were **rolled back wholesale**: the criteria written for the downstream
ambiguity mechanisms from the first six rounds before 4.9.9 (candidate-provider priority /
candidate-signature comparison / owner compatibility inference / IR-side named-argument fallback /
the E5006 prohibition at the imported-name resolution point) were retired along with the
mechanisms—the mechanism no longer exists, so the tests have no subject under test. These deletions
are registered as a batch under coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 downstream-mechanism
    criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained tests pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit; neither the parent commit
    nor that version’s committed table included it. After the prohibition was withdrawn, there was
    no subject under test, so this batch does not decrement the committed table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture’s
    behavior no longer holds); the corpus differential-baseline entry with the same name was deleted
    in the same batch. The baseline accounting is stated separately: **relative to immediate parent
    commit `ac810e97`, 405 → 404 rows** (the intermediate state had included the fixture);
    **relative to the pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained tests = **the incident-history gate** (they pin a real
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-phase
  parameter name, leaving `E1014 available` empty); most of the first six rounds’ mechanism criteria
  among the 28 retired tests originally qualified for the incident-history gate, but the reason for
  this batch’s deletion was **not** the three gates (it was not a judgment that they were
  worthless); the mechanism under test was rolled back.
- **Replacement coverage**: bare-name-import cross-unit named arguments = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver tests + 5 integration tests) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax and is a
  defensive guard that prevents accidental deletion).
- **Figures** (after this batch’s regeneration): 2680 repository-wide `#[test]` entries / 334 files;
  previous committed table 2688 entries → current tree 2680 entries (−8); 1 entry exists in the
  current tree but not in the old table, 9 entries exist in the old table but not in the current
  tree, and 0 same-key rows changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back wholesale.

## Sample Audit Repeal (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “genuine support rate” of clause citations,
but after 0.6-18 the retention rule no longer examines citations (it changed to “for the same symbol
and result category, retain only the strongest test,” reducing the test pool from 3408 to 2055). Of
the original 40 samples, 38 no longer existed, so the audit’s `--check` consistently reported
“missing 38 entries, extra 38 entries”—keeping it would only produce a permanent alarm. Therefore,
it was **repealed and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (40 item-by-item decisions and
rationales).

**Generator dependency removed**: the generator previously read that JSON and classified “audit
confirmed genuine support” as “clause gate + retain.” That branch has been removed—**clause
citations no longer have an “audit-confirmed” tier** and uniformly fall under “clause / pending
verification.”

**Distribution changes** (not one of the 2055 repository-wide `#[test]` entries was changed; the TSV
was regenerated): retain 746 → 737 (−9: the 9 entries previously confirmed by the audit to have
genuine support moved back to pending verification); pending verification 1045 → 1054; by gate:
Clause 811 → 808, pending adjudication 496 → 499 (the others are unchanged: incident history 313 ·
proof 424 · fails both 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back wholesale.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (both outputs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical classification, and its boundaries are stated faithfully:

- **Delegated assertions are identified only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “no assertions”—the first batch of 26 (21 retired / 5 retained) and the second
  batch of 18 (11 retired / 7 retained) had every function body manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator extracts a function body, it
  balances braces; braces in string/character literals and comments can throw the balance off and
  truncate the body—`test_prefix_info_lbrace` (which contains `tokenize("{")`) was once truncated at
  the end of the file, causing the “Assertion Summary” to include the rest of the file and the test
  to be classified as “pending adjudication” rather than “retirement candidate.” The generator now
  masks non-code regions (strings / character literals / line comments / block comments / raw
  strings) before balancing; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` had a `[A-Za-z_]*` that did not include digits, so a call such
  as `assert_slot_is_42(&interp)` was not recognized as an assertion, and a test containing such a
  call was misclassified as “having no assertions anywhere in the body.” At the time, 4 of the 15
  repository-wide “fails both” entries actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been widened to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criterion Correction”
  below.
- **The proof gate is not adjudicated**: every test that fails both gates is classified only as
  “pending adjudication” or “retirement candidate”; the generator never declares that a test “should
  be deleted.”
- **No cross-file deduplication**: exact duplicate tests are not identified in this table (0.6-2
  measured this at only 1%, so it does not constitute a retirement surface).
- **Clause citations uniformly require verification**: a verifiable section number in the file
  header only shows that the test “corresponds to a clause that can be identified explicitly”; it
  does not show that the citation supports the assertions. The machine does not judge whether it
  does, so even a clause-gate hit goes no further than “pending verification” and must be verified
  by a human before the test can be retained.

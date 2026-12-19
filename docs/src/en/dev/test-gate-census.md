---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus per-batch retirement records'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a rerunnable item-by-item adjudication
table. The clause-gate sample audit (40 items) measured the proportion of cases that “cited a clause
but could not support the assertion” and thereby **tightened the criteria**. That audit was
abolished and deleted in 0.6-19. **This page and the generator itself only read tests and do not
modify them**. Test retirement is performed by batch (one commit per batch, revertible as a whole
with `git revert`), and the results are recorded in the per-batch retirement sections below and in
commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                         |
| ----------------------------------- | ----------------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item adjudication table (3622 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                                     |

## Scope

### Scan Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **3622** (403 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Meaning When Matched                                           |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable reference** appears in the first 25 lines of the file: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are assessed together with the parent `mod.rs`                                                                                                                                                                                                                                | The test maps to an identifiable clause                        |
| History gate                      | The test function body, function doc comment, or **file header** (`//! Regression background: issue #226`, for example) explicitly names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                       | The test pins an incident that has actually occurred           |
| Proof gate                        | **The machine cannot determine this** (“If it were replaced with another correct alternative implementation, would it fail?” requires human judgment). Therefore, anything that fails the first two gates is always classified as “pending adjudication”, never automatically as “all gates failed”; the sole exception is a body with **not a single assertion** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned |

Rationale for tightening: The 0.6-9 clause gate required only that `§`/`RFC`/`SPEC` appear in the
file header, so 2403 items were classified as “keep”. The 0.6-10 stratified sample of 40 items
measured that **half of the citations could not support their assertions** (mis-citation rate: 50%;
95% interval: 35%–65%)—this measurement was the **direct reason for abandoning “keep based on a
single citation.”** After tightening, only section-number forms are accepted, and **having a
citation still does not mean the citation supports the assertion**—every clause citation is
classified only as “pending verification”. (This sample audit was abolished and deleted in 0.6-19:
after the test population shrank through retirement, 38 items from the original sample no longer
existed, so `--check` always reported “missing 38, extra 38”. The conclusion is retained, but the
audit artifacts are no longer maintained.)

Rationale for the file-header radius: This repository's convention is to place text such as
“Regression background: issue #N” in the file header rather than repeating it in each test comment;
looking only at the test's own comment would miss the history of the entire file (measured: 7 items
under the test's own radius, 291 under the file-header radius).

### Categories Never Marked for Retirement

The following tests are **always classified as “keep”** and are not entered into the
retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral-criteria
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Status anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                          |
| -------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two sources: the history gate, and the proof gate (spec-shaped directories / status-anchor names)                                                                           |
| Pending verification | Cites a clause (with a section number, or only an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | Fails both gates and the assertion surface contains only weak assertions (or none)—a candidate is not a verdict; the proof gate still requires manual review                     |
| Pending adjudication | Fails both gates but has strong assertions; the machine draws no conclusion                                                                                                      |

## Distribution (Current TSV)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                     | Count    |
| ------------------------------------------------------------------------ | -------- |
| Clause (with a verifiable reference)                                     | 1360     |
| History                                                                  | 672      |
| Proof (spec-shaped criteria surface / status anchors)                    | 862      |
| Pending adjudication (fails both gates; proof gate awaits manual review) | 722      |
| All gates failed (no assertions in the body)                             | 6        |
| **Total**                                                                | **3622** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1534** | 737 (+797)                        |
| Pending verification | 1712     | 1054 (+658)                       |
| Pending adjudication | 301      | 203 (+98)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3622** | 2055 (+1567)                      |

Composition of “keep”: 1534 = proof gate 862 (spec-shaped criteria surface 775 + status
anchors 87) + history gate 672. File-level scope: among 403 test files, the **clause gate** covers
**159**.

Current full regeneration: 3622 rows across 403 test files; each key is recorded in the TSV, and
`--check` validates that this page matches the current tree.

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Composition of “keep”**: 737 = proof gate 424 (spec-shaped criteria surface 390 + status
   anchors 34) + history gate 313. Of the original 2897 items, the 2121 that had been kept “merely
   on the strength of a citation” are now pending verification (after the sample audit was abolished
   in 0.6-19, the 9 items previously classified as “audit confirmed genuine support” were also moved
   to pending verification—clause citations no longer have an “audit confirmed” tier).
2. **History gate 47 → 313**: this is not an increase in actual history signals, but **relocation of
   labels**—in 0.6-9, an item that matched both the clause and history gates was recorded under the
   clause gate. After tightening, a clause match no longer automatically resulted in “keep”, so
   these items had to be caught by the history gate and their counts folded into it. The total
   number kept was therefore unaffected (these tests were also classified as “keep” in 0.6-9).

File-level scope at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion counted 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures form the baseline for the first comparison. The reasons for each difference
are listed below:

| Item                            | 0.6-2 Survey                  | This Census                                                                                                  | Reason for the Difference                                                                                                                                                                                                                                                                                |
| ------------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                         | 2 check-criterion regression tests for E3005 and E3022 were added after 0.6-2; then 21 no-assertion tests were removed under the first-batch list, 11 weak-assertion tests under the second-batch list, 2 under the third-batch list, 1 under the fourth batch, and 1353 under the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                          | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                                  |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 by item                                                                      | The criterion was tightened from “the word appears” to “a section number `§<number>` is present,” so the file count was nearly halved; the fifth batch retired 902 items, and after the sample audit was abolished in 0.6-19, another 9 moved from “keep” to pending verification                        |
| History signals                 | 442 items / 148 files         | 313 items in the gate; three radii: test itself 7 / file header 291 (38 files) / entire file 1218 (79 files) | The 148 files in the 0.6-2 survey were broader than this census's entire-file radius of 79 files, and its vocabulary/scope was larger; this census strictly uses the four signals stated here                                                                                                            |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                   | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gates' authority                                                                                                                                                                                 |
| Weak assertions                 | 473 (14%)                     | See the TSV “Assertion Summary” column                                                                       | The counting units differ: 0.6-2 counted by patterns that assert only `is_ok`/`is_some`; this census uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                      |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2403
   items were classified as “clause/keep”; the sample audit measured a 50% mis-citation rate (95%
   interval: 35%–65%)—a “citation” and a “citation that supports the assertion” are different
   things, and the old criterion treated the former as the latter. (This sample audit was abolished
   and deleted in 0.6-19; its conclusion is retained. The reason for deletion appears in “Abolition
   of the Sample Audit” below.)
2. **After tightening, approximately 1202 items genuinely had clause support** (range: 846–1557);
   the rest either await verification and supporting evidence or should be adjudicated through the
   history/proof gates.
3. **The retirement surface is unrelated to mis-cited clauses**: the 136 candidates had nothing to
   do with clauses (no assertions/weak assertions). The first batch retired 21 items, the second
   batch retired 11, generator correction added 1, the third batch removed 2, the 0.6-15 criterion
   correction removed 3, the redundant scan removed 1, the fourth batch removed 1, and the fifth
   batch removed 1353 (mechanically retiring all but the strongest test for the same symbol and
   result category), leaving 61 candidates. The fifth batch's retirement count by gate was: clause
   902 · pending adjudication 428 · proof 23 · history 0 · all gates failed 0—**not a single
   history-gate or zero-assertion item was removed**.
4. **The history gate is the largest legitimate source of “keep”** (313 items): it demonstrates that
   “pinning an actual incident” is more reliable than copying a phrase from an RFC.

## First Retirement Batch (Executed, 2026-11-06)

**First batch: of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, retire
21 and keep 5** (a single directory cluster; criterion = all **three gates fail** under Part Seven
of coding-rules: no clause gate, no history gate, and not a single assertion in the body). The
0.6-11a adjudication table provides the item-by-item decisions and “same-cell coverage” (delete 21 /
keep 5). This page does not repeat the reasons and records only the execution results.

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
- **5 kept** (the adjudication table could not identify replacement coverage, so they were kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together), so `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
retire 11 and keep 7** (a single directory cluster = the Pratt prefix-parsing module; criterion =
all **three gates fail** under Part Seven of coding-rules: no clause gate, no history gate, and the
body contains only weak assertions such as `is_some()` / `is_none()`—neither binding power nor parse
result is pinned).

The difference between this batch and the first must be made explicit: these tests **contain
assertions** and are not empty tests. The reason for retirement is “all three gates fail + zero
criterion increment,” not “there are no assertions”—each item selected for deletion identifies a
**unit-level replacement coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every replacement
  follows the **same** `parse_expression → parse_prefix → prefix_info` path and makes stronger
  assertions (pinning the AST shape rather than merely checking `is_some`): `test_parse_int_literal`
  / `test_parse_float_literal` / `test_parse_string_literal` / `test_parse_bool_true` /
  `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` / `test_parse_return_expr`
  in the same file, as well as `test_grouped_expr` / `test_tuple` / `test_list_literal` /
  `test_list_empty` / `test_ref_expr` in `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the item-by-item reasons (Task 0.6, second
  test-retirement batch). The reasons fall into two categories: **the proof gate holds** (the first
  three, together with `test_prefix_info_at` and `test_prefix_info_eof`, are the **only unit-level
  observation points** for their respective facts, and no second unit test in the repository
  observes them), and **the history gate holds** (`break_removed` / `continue_removed` explicitly
  cite #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together), so `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals — fixed.**

The old implementation obtained a function body by balancing braces without distinguishing real code
from braces in string/character literals or comments. Forms such as `tokenize("{")` are common in
Rust source, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was once truncated to the end of the file, causing the “Assertion Summary”
to take in the rest of the file (`matchesx11 assertx24 …`) and the item to be binned as “pending
adjudication” rather than “retirement candidate”—a **misclassification**.

Fix: add `mask_noncode`, which first replaces the contents of string literals / character literals /
line comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved exactly, so line numbers and line counts do not
change), and then balances braces. **The mask is used only to locate function-body boundaries**;
assertion statistics and the history gate still read the original source, and the criteria
themselves have not been relaxed. `--selftest` gained 4 cases (paired and unpaired braces in
ordinary strings, braces in raw strings and block comments, and braces in character literals), each
followed by a sentinel test—the old implementation found the wrong boundary in all 4 cases, while
the new implementation finds all of them correctly.

### Tests Affected by the Same Bug: 11

Counting method: compare **the function-body boundaries before and after the fix** for each test in
each file (the old implementation balanced raw literals; the new implementation balances after
masking), and count every test whose boundaries differ. Of 3413 tests in the repository, the old
implementation found the wrong boundary for **11**:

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

### Binning Differences Before and After the Fix: 2

Of the other 9, **8 affected only the “Assertion Summary” column** (their bins did not change), and
**1 did not change even its summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, which contained no assertion keywords). The eight
summary changes are listed item by item in the commit message.

| Test Name                   | File                                          | Old Bin                                     | New Bin                                         | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The actual function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and body contain no section number, issue/regression/defect/incident ⇒ both the clause gate and history gate fail, and the body contains only weak assertions such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                             |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” falsely triggering the history gate; the actual function body contains none of these terms ⇒ the history gate no longer holds; the file header contains verifiable references (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches but has not been confirmed by the sample audit ⇒ pending verification |

The distribution changed accordingly: clause 1713 → 1714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2121 → 2122 · pending adjudication 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count did not change (3413)**—this round changed only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: adjudicate the five retirement candidates under `src/middle/passes/codegen/tests/`;
retire 2 and keep 3.** (a single directory cluster = the `middle::passes::codegen` module under
test; criterion = all **three gates fail** under Part Seven of coding-rules.)

This batch continues the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests belong to
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from
    comments): both use `run_fixture()` + `assert_slot_is_42(&interp)`. Its doc comment claims to
    verify that “the `execute_module` entry path returns non-Void,” but the body never observes the
    return value of `execute_module` (`run_fixture` discards it with `.expect(...)`)—the claimed
    intent is not implemented, and the body is a pure duplicate ⇒ zero criterion increment.
    Replacement coverage = `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strict
    coverage: positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)`, identical to the inline `Symbol` in this test). “A
    name that was never inserted cannot be found” and “it cannot be found after being popped” follow
    the same path in `SymbolScopeManager::lookup` (each layer performs `scope.get(name)`, and a miss
    returns `None`) ⇒ this test adds zero increment. Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that
    “executes without a serialization round trip” (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate
    overflow checks that do not cover this function; no second test in the repository causes
    `to_reg` to overflow). `is_err()` is a discriminating assertion (removing the guard would make
    it fail), not merely evidence that the code did not panic.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together), so `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**, See “Generator Criteria Correction” Below)

The census's recognition of delegated assertions, `\b(assert|check)[A-Za-z_]*\s*\(`, **could not
match helpers with digits in their names**: `[A-Za-z_]*` does not include digits, so calls such as
`assert_slot_is_42(&interp)` were not recognized as assertions— 2 of the 5 candidates in this batch
were consequently mis-binned as “no assertions in the body”.

After reviewing all 15 repository-wide “all gates failed” items item by item (relaxing helper names
to include digits and additionally recognizing the `match` + `panic!` form), **4 did in fact contain
assertions**—3 used the numeric helpers above (`assert_slot_is_42`), and 1 was
`src/backends/interpreter/tests/weak.rs`'s `test_weak_from_arc` (the `match` + `panic!` form;
test-specification rule 6.1 requires `assert!(matches!(...))`, but it does assert). The remaining 11
genuinely contained no assertions.

**Directly removing these 4 based on the machine's “all gates failed” classification would have
wrongly deleted tests with criteria**—the item-by-item human adjudication in this batch prevented
that; the generator-side fix appears in “Generator Criteria Correction (0.6-15)” below.

## Generator Criteria Correction (0.6-15)

**Two criteria blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411);
it changes only how the generator recognizes whether a body contains an assertion.

### What Was Fixed

1. **The name portion of delegated assertions was relaxed to allow digits**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing them were
   treated as having “not a single assertion in the body”.
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in one of the arms, but `assert!` is not lexically visible. Recognition method: scan the
   expression from the `match` keyword to the first `{`, then determine the block boundary by
   **brace balancing**; only a `panic!(` inside that block counts. **The decision is made on masked
   lines**—braces in strings and comments do not participate in balancing, and a `panic!` in a
   comment is not treated as an assertion.

### Binning Differences: 3 (Gates and Dispositions Changed)

| Test Name                                           | File                                           | Old Bin                                 | New Bin                                     | Basis                                                                                                                                                                                                                                                          |
| --------------------------------------------------- | ---------------------------------------------- | --------------------------------------- | ------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | All gates failed / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not determine its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | All gates failed / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern could not match it; it is now recognized as an assertion                                                                                       |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | All gates failed / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip test)                                                                                                                                                                                                              |

Another **77 items changed only the “Assertion Summary” column** (their gates and dispositions did
not change): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3;
`src/package/tests/cache.rs`: 1—helper names containing digits).

**The relaxation changes only the “all gates failed” tier**: this tier is the machine's **confident
verdict** (not a single assertion in the body), and its criterion is a hard requirement; “retirement
candidate” is only a pool awaiting manual review, so the size of that pool is not a verdict. All
other bins continue to use their original criteria. The result: gate all gates failed 14 → 11 ·
pending adjudication 923 → 926; disposition retirement candidate 103 → 100 · pending adjudication
411 → 414.

### Existing 11 “All Gates Failed” Items: Item-by-Item Review

After reading the original source of all 11 repository-wide “all gates failed” items, **all 11
genuinely contain no assertions** (no `assert*` / `check*` helpers, no `match` + `panic!` form, and
no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, which guarantee only that it does not crash                          | Genuinely no assertions (proves only that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains their contexts, and discards them              | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (proves only that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (proves only that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the LSP / REPL and discards them (inside the wasm32 cfg gate)                        | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Five of these (`test_normalizer_context` and the four in reducer.rs) were classified as “keep” in
the 0.6-11a adjudication table because **no replacement coverage could be identified**; the
conclusion of this review agrees.

### Reverse Spot Check: Did the Relaxation Go Too Far?

From the 88 items “newly recognized as assertions,” 5 were sampled with the fixed seed (20261107)
and read in the original source to confirm that they really assert:

| Spot-Check Item                                             | File                                                 | Assertion in the Original Source                                                                                                    |
| ----------------------------------------------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of the `match`; otherwise `panic!("Expected AssocType")`                                 |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; otherwise `panic!("expected InvalidPackage, got …")`                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing the constraint type in the matching arm; otherwise `panic!("不是 Dynamic 变体…")`                         |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; otherwise `panic!("Expected TokensDelta variant")`                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message; otherwise `panic!("不是 Disproved…")` |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The negative controls were also
added to `--selftest`: a `match` with no `panic!`, and a `panic!` that appears only in a comment;
neither may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator is rolled back to the old implementation (`HELPER_RE` without digits + `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **fail**, with exit code 1;
the new implementation passes all of them.

### Rollback

The generator and census table are committed together, so `git revert <sha>` restores everything.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend's test directory), retire 1 and keep 9** (a
single directory cluster; all three files were read together before adjudication:
`tests/bytecode_load.rs`: 4 items · `tests/weak.rs`: 2 items · `executor/tests/debug.rs`: 4 items).
Criterion = the **three gates** under Part Seven of coding-rules; retention criterion = “a
unit-level observation point can only be replaced by another unit test; corpus/integration tests
belong to the process-boundary layer”; **a deletion decision must identify a specific replacement
coverage test name; if none can be identified or the code cannot be understood, retain the test**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and `capture_stack`) and makes a **strictly stronger** assertion: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning the top position), whereas the
  listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient)—the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each item in the
  original source, each is the **only unit-level observation point** for some property (the
  magic-number and version branches of load are distinct, the YXBC routing layer, both sides of
  Weak's Some/None, stepping with no frames, the stack pop in step_out, and an empty stack after
  running to completion), so no unit test that could replace them could be identified ⇒ retain under
  the hard requirement. See the commit message for the item-by-item basis (the adjudication table is
  not included in this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counts `-#[test]` on 1
  line and `+#[test]` on 0 lines; the dominator test `test_capture_stack_during_execution` passes
  when run on its own. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 ·
  clause 1713 · history 313 · proof 447 · all gates failed 11 · pending verification 2121 ·
  keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together), so `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: mechanically retire 1353 unit tests under the rule “for the same symbol and result
category, keep only the strongest test”** (only unit tests under `src/**/tests/**` were changed; no
test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without item-by-item argument)**:
  - Tested symbol = a repository symbol invoked in the test body (including one level of forwarding
    through a helper function in the same file); when multiple symbols are reached, classify by the
    **primary symbol** (the first repository call). Symbols are qualified by repository path and are
    not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal, keep the first
    occurrence in the file.
  - When one test asserts multiple categories (making the primary category indeterminate), **keep
    it** rather than guessing.
- **Three exceptions (not one item was removed)**: ① names or comments explicitly mention `issue #`
  / regression / defect / incident (history gate); ② a symbol has only one test (deleting it would
  leave the symbol without a unit-level observation point); ③ `#[should_panic]` is the symbol's only
  should_panic case. **0** of the 313 history-gate items and **0** of the 11 “all gates failed”
  items were retired.
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  on 1353 lines and `+#[test]` on 0 lines. Census (by gate, current values after the sample audit
  was abolished in 0.6-19): clause 808 · history 313 · proof 424 · pending adjudication 499 · all
  gates failed 11. Census (by disposition, current values): keep 737 · pending verification 1054 ·
  pending adjudication 203 · retirement candidate 61. This batch's retirement count by gate was:
  clause 902 · pending adjudication 428 · proof 23 (in 0.6-19, 9 items previously classified as
  “audit confirmed genuine support” were reclassified as pending verification, so the current
  gate/disposition figures differ from those at the moment the fifth batch was closed).
- **Cleanup alongside deletions**: helper functions used only by deleted tests, imports that became
  invalid, and struct fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two kinds of out-of-scope deletion that must be recorded**: 29 items that the census originally
  classified as “keep” were still deleted by this batch's rule—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false matches on **domain terms**
  such as “guard” or “preserves”, for example `test_while_guard_scope_balanced`) and 6 items whose
  clause support had been confirmed by the audit. This batch followed the closed list of the three
  exceptions stated here and did not additionally protect these two categories; to restore them,
  fill them back using the keep/delete comparison table in this page.
- **Failure and abolition of the sample audit**: the 40-item sample was drawn from the test
  population with a fixed seed, and after the fifth batch, 38 items in the original sample no longer
  existed, so the audit's `--check` always reported “missing 38, extra 38”. This sample audit was
  abolished and deleted in 0.6-19 (the script, data file, and the generator's dependencies on it
  were all removed); see “Abolition of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are committed
  together), so `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: mechanism rollback in the 4.9.9 narrowing round—retire 28 tests deleted along with
the mechanism; the 4 prohibition criteria were never committed.** This batch does not use the three
gates to decide what should be kept. Instead, the mechanism under test was **rolled back as a
whole**: the criteria written for downstream ambiguity mechanisms in the first six rounds before
4.9.9 (candidate-provider priority / candidate-signature comparison / owner-compatibility inference
/ IR-side named-argument fallback / import-name resolution-point E5006 prohibition) were retired
along with the mechanism—the mechanism no longer exists, so the tests have no object under test.
These deletions are registered as a batch under 7.3 of coding-rules and do not enter the
retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 (28 deleted: 27 criteria for
    downstream mechanisms from the first six rounds + 1 criterion for named arguments through an
    alias import). The 2 retained items pin the minimum fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the file—the file existed only in an intermediate 4.9.9 commit and was included neither in the
    parent commit nor in that version's test inventory; after the prohibition was withdrawn, there
    was no object under test, so this batch does not decrement the inventory.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture's
    behavior no longer holds); the same-named corpus differential-baseline entry was deleted in the
    same batch. Baseline accounting is stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state once included the fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained items = **history gate** (they pin a real defect registered
  in 4.9.9: cross-unit named arguments could not obtain declaration-time parameter names, leaving
  `E1014 available` empty); among the 28 retired items, the mechanism criteria added in the first
  six rounds were mostly originally in the history gate, but this batch's reason for deletion **is
  not** the three gates (they were not judged worthless); the mechanism was rolled back.
- **Replacement coverage**: cross-unit named arguments through a bare-name import = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no substitute
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver-level + 5 integration-level) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this form is unreachable under the public syntax and is a
  defensive guard whose unit test prevents accidental deletion).
- **Figures** (after this batch's regeneration): repository-wide `#[test]`: 2680 items / 334 files;
  the previous checked-in table: 2688 items → the current tree: 2680 items (−8); the current tree
  contains 1 item absent from the old table, and the old table contains 9 items absent from the
  current tree; 0 same-key rows were recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  committed together), so `git revert <sha>` rolls it back as a whole.

## Abolition of the Sample Audit (0.6-19)

**Rationale**: The sample audit (0.6-10) measured the “actual support rate of clause citations,” but
after 0.6-18 the retention rule no longer examines citations (it changed to “for the same symbol and
result category, keep only the strongest test,” reducing the test population from 3408 to 2055). Of
the original 40-item sample, 38 items no longer exist, so the audit's `--check` always reported
“missing 38, extra 38”—keeping it would produce a continuous alarm. Therefore, it was **abolished
and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-item sample with a fixed seed) and its JSON data file (40 item-by-item decisions and rationales).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit confirmed genuine support” as “clause gate + keep”; that branch was
deleted—**clause citations no longer have an “audit confirmed” tier** and are always classified as
“clause / pending verification”.

**Distribution change** (all 2055 repository-wide `#[test]` items are **unchanged**; the TSV was
regenerated): keep 746 → 737 (−9: the 9 items confirmed by the audit as genuinely supported fell
back to pending verification); pending verification 1045 → 1054; by gate: clause 811 → 808, pending
adjudication 496 → 499 (unchanged: history 313 · proof 424 · all gates failed 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are committed together), so `git revert <sha>` rolls it back as a whole.

## Reruns and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (both runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs only lexical adjudication, and states its boundaries honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with either prefix, it is
  misclassified as “no assertions”—the first batch of 26 (21 retired / 5 kept) and the second batch
  of 18 (11 retired / 7 kept) were all manually reviewed function body by function body.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in strings/character literals and comments throw the balance off,
  truncating the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated to the end of the file, causing the “Assertion Summary” to take in the rest of the
  file and the item to be binned as “pending adjudication” rather than “retirement candidate”. It
  now masks non-code regions (strings/character literals/line comments/block comments/raw strings)
  before balancing the braces; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` are not recognized as assertions—tests containing such calls are
  misclassified as having “not a single assertion in the body”. At the time, 4 of the 15
  repository-wide “all gates failed” items actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and the
  `match` + `panic!` form has been added; see “Generator Criteria Correction” below.
- **The proof gate is not adjudicated**: every test that “fails both gates” is classified only as
  “pending adjudication” or “retirement candidate”; the generator never declares that a test “should
  be deleted”.
- **No cross-file deduplication**: completely duplicate tests are not identified in this table (the
  0.6-2 survey measured only 1%, which does not constitute a retirement surface).
- **Every clause citation is pending verification**: a verifiable section number in the file header
  only means that the test “maps to an identifiable clause”; it does not mean that the citation
  supports the assertion. The machine does not determine whether it does, so even a clause match is
  classified only as “pending verification” and must be verified by a human before it can be kept.

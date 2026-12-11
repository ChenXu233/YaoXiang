---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list along with retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clauses / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing an item-by-item decision table that can
be rerun. A 40-entry sample audit of the clause gate measured the proportion of cases where “a
clause was cited but could not support the assertions” and **tightened the criteria** accordingly.
That audit was repealed and deleted in 0.6-19. **This page and the generator itself only read tests
and never modify them**; test retirement is performed in batches (one commit per batch, fully
revertible with `git revert`), and execution results are recorded in the retirement subsections for
each batch below and in commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (3,323 rows plus header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Definitions

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **3,323** (388 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Meaning of a hit                                               |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | An **auditable entry** appears within the first 25 lines of the file: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are evaluated together with their parent `mod.rs`                                                                                                                                                                                                                                                 | The test maps to an identifiable clause                        |
| Incident-history gate             | The test function body, function documentation comment, or **file header** (such as `//! Regression background: issue #226`) identifies a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                            | The test pins an incident that has actually occurred           |
| Proof gate                        | **The machine cannot decide this** (“If it were replaced with another correct alternative implementation, would it fail?” requires human judgment). Therefore, anything that fails both preceding gates is classified as “pending adjudication” and is never automatically classified as “neither passes.” The sole exception is when the body contains **no assertions at all** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned |

Rationale for the tightening: the clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, resulting in 2,403 tests being classified as “keep.” A 40-entry stratified
sample measured in 0.6-10 found that **half of the citations could not support their assertions**
(50% miscitation rate, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning
“keep based on a single citation.”** After tightening, only section-number forms are accepted, and
**having a citation still does not mean that the citation supports the assertion**—clause citations
are always classified only as “pending verification.” (The sample audit was repealed and deleted in
0.6-19: as the audit pool shrank following test retirement, 38 of the original samples no longer
existed, so `--check` always reported “38 missing, 38 extra.” The conclusion is retained, but the
audit artifacts are no longer maintained.)

Rationale for the file-header radius: this repository's convention is to write “Regression
background: issue #N” in the file header rather than repeat it in each test comment. Looking only at
a test's own comment would miss the incident history of the entire file (measured: 7 entries within
the test's own radius, 291 within the file-header radius).

### Categories Never Marked for Retirement

The following tests are **always “kept”** and do not enter the retirement-candidate pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                     |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: the incident-history gate is hit, or the proof gate applies (spec-shaped directory / current-state anchor name)                                                             |
| Pending verification | A clause is cited (with a section number, or only a whole RFC without a section number), but the citation has not been confirmed by a human—it must be verified before the test can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires human review                         |
| Pending adjudication | Both gates fail, but there are strong assertions; the machine reaches no conclusion                                                                                                         |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                  | Count     |
| --------------------------------------------------------------------- | --------- |
| Clause (with an auditable entry)                                      | 1,207     |
| Incident history                                                      | 653       |
| Proof (spec-shaped criterion surface / current-state anchor)          | 756       |
| Pending adjudication (neither gate passes; proof awaits human review) | 701       |
| Neither passes (no assertions in the body)                            | 6         |
| **Total**                                                             | **2,830** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,409** | 737 (+672)                        |
| Pending verification | 1,545     | 1,054 (+491)                      |
| Pending adjudication | 294       | 203 (+91)                         |
| Retirement candidate | 75        | 61 (+14)                          |
| **Total**            | **3,323** | 2,055 (+1,268)                    |

Keep breakdown: 1,409 = proof gate 756 (694 spec-shaped criterion surface + 62 current-state
anchors) + incident-history gate 653. File coverage: among 388 test files, the **clause gate**
covers **149**.

Regeneration reconciliation (after type-representation closure in 4.9.11): compared with the
ingested table before 4.9.11 (2,811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
4 genuine hkt criteria, ghost arguments/conflict sets/field-ignore P3 criteria, etc.), and 0 were
removed; renames are recalculated by matching names. Row count: 2,830, recorded key by key in the
TSV.

The latest full regeneration (after type-representation closure in 4.9.11) produced 2,830 rows,
matching the current tree key by key (`--check` exits with 0).

### Two Criteria Changes at 0.6-19

1. **Keep breakdown**: 737 = proof gate 424 (390 spec-shaped criterion surface + 34 current-state
   anchors) + incident-history gate 313. Of the original 2,897, the 2,121 tests that had been “kept
   based on a single citation” are now classified as pending verification. After the sample audit
   was repealed in 0.6-19, the 9 tests that had previously been classified as “audit-confirmed
   genuine support” were also moved to pending verification—clause citations no longer have an
   “audit-confirmed” tier.
2. **Incident-history gate 47 → 313**: these are not new incidents, but **label reclassification**.
   In 0.6-9, a test that hit both the clause and incident-history gates was counted under the clause
   gate. After tightening, a clause hit no longer automatically meant “keep,” so these tests must be
   caught by the incident-history gate. The total number kept is therefore unchanged (this batch was
   also kept in 0.6-9).

File coverage at the time: among 285 test files, **136** had an **auditable section number** in the
file header (the old 0.6-9 criterion counted 221).

## Reconciliation Between the 0.6-19 State and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first comparison. The reasons for each difference
are listed below:

| Item                           | 0.6-2 survey                   | This run                                                                                                   | Reason for the difference                                                                                                                                                                                                                                                                                         |
| ------------------------------ | ------------------------------ | ---------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3,443                          | 2,055                                                                                                      | 2 tests were added after 0.6-2 (check-criteria regression tests for E3005 and E3022); 21 no-assertion tests were removed according to the first retirement list, 11 weak-assertion tests according to the second, 2 according to the third, 1 according to the fourth, and 1,353 according to the fifth; net −388 |
| Number of test files           | 296                            | 285                                                                                                        | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                                           |
| Clause gate                    | 227 files (77%)                | 136 files after tightening; 808 by item                                                                    | The criterion was tightened from “the token appears” to “there is a section number `§<number>`,” nearly halving the file count; the fifth batch retired 902 entries, and 9 more moved from “keep” to pending verification after the sample audit was repealed in 0.6-19                                           |
| Incident-history signal        | 442 entries / 148 files        | 313 within the gate; three radii: test's own 7 / file header 291 (38 files) / entire file 1,218 (79 files) | The 148 files in the 0.6-2 survey were broader than the current entire-file radius of 79 files; its vocabulary and scope were larger. The current run strictly applies the four signals on the card face                                                                                                          |
| Characterization strong signal | 1,176 (34%) / strong 631 (18%) | Not measured                                                                                               | Characterization is not one of the three gates; mixing it into a retirement conclusion would exceed the gate's authority                                                                                                                                                                                          |
| Weak assertions                | 473 (14%)                      | See the TSV “Assertion Summary” column                                                                     | The counting units differ: 0.6-2 counted the pattern “only asserts is_ok/is_some,” whereas the current run uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                         |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2,403
   tests were classified as “clause/keep,” and the measured miscitation rate was 50% (95% interval
   35%–65%)—“citation” and “citation supporting the assertion” are different things, and the old
   criterion treated the former as the latter. (The sample audit was repealed and deleted in 0.6-19;
   its conclusion is retained. See “Repeal of the Sample Audit” below for the reason for deletion.)
2. **After tightening, approximately 1,202 tests genuinely have clause support** (range 846–1,557);
   the rest either await supplementary evidence through pending verification or should have been
   decided through the incident-history/proof gates from the outset.
3. **The retirement surface is unrelated to the clause miscitation surface**: the 136 candidates had
   no relation to clauses (no assertions/weak assertions). The first batch retired 21 tests, the
   second retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15
   criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and
   the fifth batch removed 1,353 under the mechanical rule “for the same symbol and result category,
   keep only the strongest test,” reducing the candidates to 61. Fifth-batch retirement by gate:
   clause 902 · pending adjudication 428 · proof 23 · incident history 0 · neither passes 0—**not a
   single test was removed from the incident-history gate or zero-assertion line**.
4. **The incident-history gate is the largest legitimate source of kept tests** (313): it
   demonstrates that “pinning a real incident” is more reliable than “copying a line from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: 21 of the 26 “no-assertion” tests under `src/frontend/core/types/eval/tests/` were
retired, and 5 were kept** (single directory cluster; criterion = all **three gates in Part Seven of
coding-rules** fail: no clause gate, no incident-history gate, and no assertions in the body). The
item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a decision table (21
deleted / 5 kept). This page does not repeat the reasons; it records only the execution result.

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
- **5 kept** (the decision table could not identify replacement coverage, so they were kept as
  required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: 11 of the 18 “weak-assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`
were retired, and 7 were kept** (single directory cluster = the pratt prefix-parsing module;
criterion = all **three gates in Part Seven of coding-rules** fail: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—neither binding power nor the parse result is pinned).

The difference between this batch and the first must be made clear: these tests **do contain
assertions** and are not empty tests. The reason for retirement is “all three gates fail + zero
criterion increment,” not “no assertions”—every test selected for deletion identifies a
**replacement unit test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every test follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and has stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message (Task 0.6, second test-retirement batch) for the
  item-by-item reasons. The reasons fall into two categories: the **proof gate applies** (the first
  three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole **unit-level**
  inspection points for their corresponding facts, and the repository has no second unit test that
  observes them), and the **incident-history gate applies** (`break_removed` / `continue_removed`
  name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Generator Fix (0.6-13)

**`body_span` truncated function bodies when braces appeared inside literals — fixed.**

The old implementation obtained function bodies by balancing braces and did not distinguish real
code from braces in strings, character literals, or comments. Forms such as `tokenize("{")` are
common in Rust source, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was formerly truncated to the end of the file, and the “Assertion Summary”
was taken from the remainder of the file (`matchesx11 assertx24 …`), causing it to be bucketed as
“pending adjudication” rather than “retirement candidate”—**the bucket was wrong**.

Fix: add `mask_noncode` to first replace the contents of string literals, character literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines exactly, so line numbers and line counts do not change),
and only then balance braces. **The mask is used only to locate function-body boundaries**;
assertion statistics and the incident-history gate still read the original source, and the criteria
themselves were not relaxed. `--selftest` gained 4 cases (paired and unpaired braces in ordinary
strings, braces in raw strings and block comments, and braces in character literals), each followed
by a sentinel test. The old implementation found the wrong boundary in all 4 cases; the new
implementation finds all of them correctly.

### Tests Affected by the Same Bug: 11

Counting method: compare the **function-body boundaries before and after the fix** test by test and
file by file (old implementation: balance raw braces; new implementation: balance after masking).
Tests with different boundaries are affected. Of 3,413 repository-wide tests, the old implementation
found the wrong boundary for **11**:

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

### Before/After Bucket Differences: 2

Of the other 9, **8 affected only the “Assertion Summary” column** (the bucket was unchanged), while
**1 did not even change the summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, which contained no assertion tokens). The 8 summary
changes are listed item by item in the commit message.

| Test name                   | File                                          | Old bucket                                  | New bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number, issue/regression/defect/incident ⇒ both the clause gate and incident-history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires human review)                                     |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep                     | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” causing a false incident-history-gate hit; the real body contains no such wording ⇒ the incident-history gate no longer applies; the file header contains auditable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but it is not confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1,713 → 1,714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2,121 → 2,122 · pending adjudication 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3,413)**—this round changed only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept.** (single directory cluster = the `middle::passes::codegen` module under
test; criterion = all **three gates in Part Seven of coding-rules** fail.)

This batch follows the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus and integration tests are at
the process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **verbatim
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from the
    function name): both are `run_fixture()` + `assert_slot_is_42(&interp)`. Its documentation
    comment claims to verify that “the `execute_module` entry path returns non-Void,” but the body
    never observes the return value of `execute_module` (`run_fixture` discards it with
    `.expect(...)`)— the claimed intent was not implemented, and the function body is a pure
    duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    `scope_level` count, and the inserted `Symbol` shape
    (`symbol("a", Int(64), Local(0), false, 0)`, identical in shape to the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (searching each layer with
    `scope.get(name)` and returning `None` when not found) ⇒ this test adds zero increment.
    Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    not go directly from serialization to execution (the serialization variant is a different path),
    and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization roundtrip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit observation point for the rejection
    branch `id > 255` in `OperandResolver::to_reg` (the bytecode layer has independent overflow
    checks and does not cover this function; no second test in the repository drives `to_reg` out of
    range). `is_err()` is a discriminating assertion (removing the guard would make the test fail),
    not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**, see “Generator Criteria Fix” below)

The census's recognition of “delegated assertions,” `\b(assert|check)[A-Za-z_]*\s*\(`, **does not
match helpers with digits in their names**: `[A-Za-z_]*` contains no digits, so a call such as
`assert_slot_is_42(&interp)` is not recognized as an assertion— and 2 of the 5 candidates in this
batch were consequently misbucketed as “no assertions in the body.”

After all 15 repository-wide “neither passes” entries were reviewed individually (broadening helper
names to include digits and additionally recognizing the `match` + `panic!` form), **4 did in fact
contain assertions**: 3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does assert). The remaining 11 genuinely contained no
assertions.

**Taking these 4 directly based on the machine's “neither passes” classification would have
mistakenly deleted tests with criteria**—they were manually adjudicated before any deletion in this
batch; the generator-side fix is described under “Generator Criteria Fix (0.6-15)” below.

## Generator Criteria Fix (0.6-15)

**Two criteria blind spots were fixed: helper names containing digits, and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3,411) and
changes only the generator's recognition of whether a body contains assertions.

### What Was Fixed

1. **The name portion of delegated assertions was opened to digits**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern did not
   match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “no assertions in the body.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in an arm, so `assert!` is not visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: scan the
   expression after the `match` keyword up to the first `{`, determine the block boundary by **brace
   balancing**, and treat the form as an assertion only if `panic!(` appears in the block. **The
   determination is performed on masked lines**— braces in strings and comments do not participate
   in balancing, and `panic!` in a comment is not treated as an assertion.

### Bucket Differences: 3 (the gate and disposition changed)

| Test name                                           | File                                           | Old bucket                            | New bucket                                  | Basis                                                                                                                                                                                                                                                         |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but that form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern did not match it; it is now recognized as an assertion                                                                                        |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization-roundtrip test)                                                                                                                                                                                                              |

Another **77 entries changed only the “Assertion Summary” column** (the gate and disposition were
unchanged): most summaries gained `match_panicxN` (the body contains a `match` + `panic!` form), and
4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3; `src/package/tests/cache.rs`: 1—helper
names containing digits).

**The relaxation changes only the “neither passes” tier**: that tier is the machine's **confident
verdict** (no assertions in the body), and its criterion is a hard requirement. “Retirement
candidate” is merely a pool awaiting human review, so its size is not a verdict. All other buckets,
including the weak-assertion pool, retain their original criteria. Result: gate neither passes 14 →
11 · pending adjudication 923 → 926; disposition retirement candidate 103 → 100 · pending
adjudication 411 → 414.

### Current “Neither Passes” Entries: 11 and Their Individual Review Conclusions

After all 11 repository-wide “neither passes” entries were read against the original source, **all
11 genuinely contained no assertions** (including no `assert*` / `check*` helpers, no `match` +
`panic!` form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                            |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 occurrences of `.expect(...)`, only guaranteeing that it does not crash                       | Genuinely no assertions (only proves that it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                      |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` values, obtains the context, and discards it                      | Genuinely no assertions                                      |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                      |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                      |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves that it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves that it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is merely a type annotation | Genuinely no assertions                                      |

Of these, 5 (`test_normalizer_context` and the 4 in reducer.rs) were classified as kept in the
0.6-11a decision table because **no replacement coverage could be identified**; the conclusions of
this review agree.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five of the 88 entries newly recognized as assertions were selected with a fixed seed (20261107),
and their original source was read to confirm that they really assert:

| Spot-check entry                                            | File                                                 | Assertions in the original source                                                                                                              |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm; `panic!("Expected AssocType")` if it does not match                                                |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | An `assert_eq!` comparing constraint types in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. Reverse controls were also added
to `--selftest`: a `match` with no `panic!`, and a `panic!` appearing only in a comment; neither may
be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

When the generator was reverted to the old implementation (`HELPER_RE` without digits + `match` +
`panic!` recognition disabled), all the newly added `--selftest` cases **failed**, with exit code 1;
the new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the whole state.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter-backend test directories), 1 was retired and 9 were
kept** (single directory cluster; all three files were read together before adjudication:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **three gates** in Part Seven of coding-rules; retention criterion = “a
unit-level observation point can only be replaced by another unit test; corpus/integration tests are
at the process-boundary layer”; **deletion requires identifying a specific replacement test name,
and a test is kept if no replacement can be identified or its source cannot be understood**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and then `capture_stack`) and has **strictly stronger** assertions: it asserts that the stack is
  nonempty and that `stack[0].function_name == "main"` (pinning the stack-top position), whereas the
  listed test only asserts `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient) —the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each test against the
  original source, each is the **sole unit observation point** for some property (the two distinct
  branches for load magic/version, the YXBC routing layer, both sides of Weak's Some/None, stepping
  with no frames, `step_out` popping the stack, and the stack being empty after running to
  completion). No unit test that could replace them could be identified ⇒ kept as required. See the
  commit message for the item-by-item basis (the decision table is not included in this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; 1 deletion = `git diff` counts 1 `-#[test]`
  line and 0 `+#[test]` lines; the dominating test `test_capture_stack_during_execution` passes on
  its own. Census: retirement candidate 99 → 98 · pending adjudication 925 → 924 · clause 1,713 ·
  incident history 313 · proof 447 · neither passes 11 · pending verification 2,121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: 1,353 unit tests were retired in bulk under the mechanical rule “for the same symbol
and result category, keep only the strongest test.”** (Only unit tests under `src/**/tests/**` were
changed; not a single test under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched.)

- **Rule (mechanically applied, without item-by-item argument)**: for the same symbol under test +
  the same assertion-result category, keep only the strongest assertion and delete the rest.
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository call). Symbols are qualified by
    repository path and are not merged across modules by bare name.
  - Result category = concrete value / a specific error code (E code) / a specific variant match /
    ok only / err only / should_panic only.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when tests in a group have equal strength,
    keep the one that appears first in the file.
  - When a test asserts multiple categories (making the primary category indeterminable), **keep
    it**; do not guess.
- **Three exceptions (not a single test was removed)**: ① the name or comment identifies `issue #` /
  regression / defect / incident (incident-history gate); ② a symbol has only one test (deleting it
  would leave the symbol without a unit observation point); ③ `#[should_panic]` is the symbol's only
  should_panic case. **Zero of the 313 incident-history-gate tests and 11 “neither passes” tests
  were retired.**
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 deletions = `git diff` counts 1,353
  `-#[test]` lines and 0 `+#[test]` lines. Census by gate (current values after the 0.6-19 repeal of
  the sample audit): clause 808 · incident history 313 · proof 424 · pending adjudication 499 ·
  neither passes 11. Census by disposition (current values): keep 737 · pending verification 1,054 ·
  pending adjudication 203 · retirement candidate 61. This batch's retirement count by gate: clause
  902 · pending adjudication 428 · proof 23 (after 0.6-19, 9 entries previously classified as
  “audit-confirmed genuine support” were reclassified as pending verification, so the current values
  by gate and disposition differ from those at the fifth-batch closure).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became unused, and struct fields that became obsolete were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two kinds of out-of-bounds deletion must be recorded**: 29 tests originally classified as “keep”
  were still deleted by this batch's rule—23 current-state anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were false-positive matches on domain
  words such as “guard” and “preserves,” for example `test_while_guard_scope_balanced`) and 6
  audit-confirmed clauses with genuine support. This batch followed the closed list of three
  exceptions on the card face and did not additionally protect these two categories; to restore
  them, backfill using the keep/delete comparison table on this page.
- **Failure and repeal of the sample audit**: the 40-entry sample was selected from the test pool
  with a fixed seed, and after the fifth batch retired tests, 38 of the original samples no longer
  existed. The audit's `--check` therefore always reported “38 missing, 38 extra.” The sample audit
  was repealed and deleted in 0.6-19 (the script, data file, and the generator's dependency on it
  were all removed); see “Repeal of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: 28 tests deleted along with the mechanism in the 4.9.9 narrowing-round rollback were
retired, while 4 prohibition criteria never entered the repository.** This batch does not use the
three gates to decide whether a test “should be kept”; instead, the mechanism under test was
**rolled back as a whole**: the criteria written for the first six rounds of the 4.9.9 pre-release
downstream-ambiguity mechanism (candidate-provider priority / candidate-signature comparison /
owner-compatibility inference / IR-side named-argument fallback / imported-name resolution-point
E5006 prohibition) were retired along with the mechanism. When the mechanism does not exist, the
test has no subject. These deletions are recorded under the “batch” rule in coding-rules 7.3 and do
not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds and 1 alias-import named-argument
    criterion). The 2 retained entries pin the minimal fix for a bare-name import.
  - `src/driver/tests/type_import_ambiguity.rs`: the 4 E5006 prohibition criteria were retired as an
    entire file. The file existed only in an intermediate 4.9.9 commit; neither the parent commit
    nor that release's ingested table included it. After the prohibition was withdrawn, there was no
    subject under test, so this batch did not reduce the ingested table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture's behavior
    no longer holds); the same-name corpus differential baseline entry was deleted in the same
    batch. The baseline is recorded separately: **relative to direct parent `ac810e97`, 405 → 404
    lines** (the intermediate state had contained this fixture); **relative to the pre-4.9.9
    baseline `08ccacc5`, 403 → 404 lines** (+1 basic fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate**: the 2 retained entries = **incident-history gate** (pinning a real defect
  registered in 4.9.9: cross-unit named arguments could not obtain the declaration-time
  formal-parameter name, leaving `E1014 available` empty). Of the 28 retired entries, most of the
  mechanism criteria newly added in the first six rounds had originally fallen under the
  incident-history gate, but the reason for retirement in this batch **was not** the three gates
  (they were not judged worthless); the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments using a bare-name import = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this shape is unreachable in the public syntax, so it is a
  defensive guard, and the unit test only prevents accidental deletion).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2,680 entries / 334
  files; the previous ingested table had 2,668 entries → the current tree has 2,680 entries (−8);
  the current tree has 1 entry absent from the old table, the old table has 9 entries absent from
  the current tree, and 0 same-key row contents were recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the whole batch.

## Repeal of the Sample Audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “true support rate of clause citations,” but
after 0.6-18 the retention rule no longer examines citations (changed to “for the same symbol and
result category, keep only the strongest test”), and the test pool shrank from 3,408 to 2,055. Of
the original 40 samples, 38 no longer existed, so the audit's `--check` always reported “38 missing,
38 extra”—retaining it would only produce a continuing alarm. It was therefore **repealed and
deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the 40
samples with a fixed seed) and its JSON data file (40 item-by-item decisions and bases).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified “audit-confirmed genuine support” as “clause gate + keep.” That branch was
removed—**clause citations no longer have an “audit-confirmed” tier** and always fall under “clause
/ pending verification.”

**Distribution changes** (not one of the repository-wide 2,055 `#[test]` entries was changed; the
TSV was regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuine
support moved back to pending verification); pending verification 1,045 → 1,054; by gate: clause 811
→ 808, pending adjudication 496 → 499 (all others unchanged: incident history 313 · proof 424 ·
neither passes 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the whole batch.

## Rerun and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs lexical adjudication only, and states its boundaries accurately:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks these prefixes, it will be misclassified
  as “no assertions”—the bodies of all tests in the first batch (26 entries: 21 retired / 5 kept)
  and second batch (18 entries: 11 retired / 7 kept) were manually reviewed individually.
- **Function-body boundaries (fixed in 0.6-13)**: when obtaining a function body, the generator
  balances braces, so braces in strings, character literals, and comments can throw off the balance
  and truncate the body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was formerly
  truncated to the end of the file, causing the “Assertion Summary” to take the remainder of the
  file and the test to be bucketed as “pending adjudication” rather than “retirement candidate.” It
  now masks non-code regions first (strings / character literals / line comments / block comments /
  raw strings) and then balances them; see “Generator Fix” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` has no digits in `[A-Za-z_]*`, so a call such as
  `assert_slot_is_42(&interp)` is not recognized as an assertion—a test containing such a call can
  be misclassified as “no assertions in the body.” At the time, 4 of the 15 repository-wide “neither
  passes” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!` form). The
  name portion has now been broadened to `[A-Za-z0-9_]*`, and recognition of the `match` + `panic!`
  form has been added; see “Generator Criteria Fix” below.
- **The proof gate is not adjudicated**: every test that fails both preceding gates is classified
  only as “pending adjudication” or “retirement candidate”; the generator never declares that it
  “should be deleted.”
- **No deduplication across files**: exactly duplicate tests are not identified in this table (0.6-2
  measured only 1%, which does not constitute a retirement surface).
- **Clause citations always require verification**: an auditable section number in the file header
  only means that “the test maps to an identifiable clause”; it does not mean that the citation
  supports the assertion. The machine does not judge whether it does, so even a clause-gate hit is
  classified only as “pending verification” and must be verified by a human before the test can be
  kept.

---
title: 'Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
entire repository according to the **three gates (clause / incident history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), producing a rerunnable item-by-item decision table.
A sample audit of the clause gate (40 entries) once measured the proportion of entries that “cited a
clause but could not support their assertions” and thereby **tightened the criteria**; that audit
was repealed and deleted in 0.6-19. **This page and the generator itself only read tests and do not
modify them**; test retirement is executed in batches (one commit per batch, fully revertible with
`git revert`), and execution results are recorded in the per-batch retirement subsections and commit
messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                              |
| ----------------------------------- | ------------------------------------------------------------------------------------ |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item decision table (3267 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                          |

## Criteria

### Scan Surface

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root package lib (`src/`, including each module’s `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **3267** (377 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | Meaning When Matched                                       |
| --------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable entry** appears in the first 25 lines of the file header: section-number form `§<数字>` (including `RFC-<数字> §<数字>` and `SPEC §<数字>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                                                          | The test maps to an identifiable clause                    |
| Incident-history gate             | The test function body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) identifies a real failure: `issue #N` / 回归 / 缺陷 / 事故                                                                                                                                                                                                                                                                                                                    | The test pins an incident that has actually occurred       |
| Proof gate                        | **The machine cannot determine this** (“if it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that fails both preceding gates is always classified as “pending judgment,” never automatically as “fail both gates”; the sole exception is a test with **no assertions at all** in its body (including no assertions delegated to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending judgment” or “no assertions” can be assigned |

Rationale for tightening: the 0.6-9 clause gate only required `§`/`RFC`/`SPEC` to appear in the file
header, so 2403 entries were classified as “Keep.” The 0.6-10 stratified sample of 40 entries
measured that **half of the citations could not support their assertions** (mis-citation rate 50%,
95% interval 35%–65%)—this measurement was the **direct reason for abandoning “keep based on a
single citation.”** After tightening, only the section-number form is accepted, and **having a
citation still does not mean that the citation can support the assertions**—all clause citations
only reach “pending verification.” (The sample audit was repealed and deleted in 0.6-19: after the
test-retirement pool shrank, 38 entries from the original sample no longer existed, so `--check`
always reported “missing 38 entries, extra 38 entries”; the conclusion is retained, but the audit
artifacts are no longer maintained.)

Rationale for the file-header radius: this repository’s convention is to write “回归背景：issue #N”
in the file header and not repeat it in individual test comments. Looking only at a test’s own
comments would miss the entire file’s incident history (measured: 7 entries at the test’s own
radius, 291 entries at the file-header radius).

### Categories Never Retired

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Status anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`.

### Semantics of Dispositions

| Disposition          | Meaning                                                                                                                                                                                          |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Keep                 | Only two cases: the incident-history gate is matched, or the proof gate applies (spec-shaped criterion surface / status-anchor name)                                                             |
| Pending verification | Cites a clause (with a section number, or citing an entire RFC without a section number), but the citation has not been manually confirmed—it must be reviewed by a person before it can be kept |
| Retirement candidate | Fails both gates and has only weak assertions (or no assertions) in its assertion surface—a candidate is not a verdict; the proof gate still requires manual review                              |
| Pending judgment     | Fails both gates but has strong assertions; the machine reaches no conclusion                                                                                                                    |

## Distribution (regenerated on 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                 | Count    |
| -------------------------------------------------------------------- | -------- |
| Clause (has a verifiable entry)                                      | 1163     |
| Incident history                                                     | 650      |
| Proof (spec-shaped criterion surface / status anchor)                | 749      |
| Pending judgment (fails both gates; proof gate awaits manual review) | 699      |
| Fail both gates (no assertions at all in the body)                   | 6        |
| **Total**                                                            | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1399** | 737 (+662)                        |
| Pending verification | 1499     | 1054 (+445)                       |
| Pending judgment     | 294      | 203 (+91)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3267** | 2055 (+1212)                      |

Keep breakdown: 1399 = proof gate 749 (spec-shaped criterion surface 688 + status anchors 61) +
incident-history gate 650. File-level count: among 377 test files, the **clause gate** covers
**140**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
pre-4.9.11 inventory (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards, four
genuine hkt criteria, ghost arguments/conflict sets/ignored fields and other P3 criteria), and none
were removed; renamed tests are recounted under the same name. Row count: 2830, with per-key records
in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2830 rows,
key-for-key consistent with the current tree (`--check` exits 0).

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Keep breakdown**: 737 = proof gate 424 (spec-shaped criterion surface 390 + status
   anchors 34) + incident-history gate 313. Of the original 2897 entries, the 2121 classified as
   “keep based on a single citation” now fall under pending verification (after the sample audit was
   repealed in 0.6-19, the 9 entries previously classified as “Keep” because the audit had confirmed
   genuine support also fall under pending verification—clause citations no longer have an
   “audit-confirmed” category).
2. **Incident-history gate 47 → 313**: these are not newly discovered incidents, but **reassigned
   labels**—in 0.6-9, an entry matching both the clause and incident-history gates was recorded
   under the clause gate. After tightening, the clause gate no longer automatically yields a Keep
   classification, so these entries must be caught by the incident-history gate, and their counts
   are merged into that gate. The total number kept is therefore unaffected (this batch was also
   classified as Keep in 0.6-9).

File-level counts at that time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation of the 0.6-19 Snapshot with the 0.6-2 Survey

The 0.6-2 survey figures are the first comparison baseline. The differences are itemized below:

| Item                           | 0.6-2 Survey                  | Current Run                                                                                                        | Reason for the Difference                                                                                                                                                                                                                                               |
| ------------------------------ | ----------------------------- | ------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3443                          | 2055                                                                                                               | 2 were added after 0.6-2 (check-criteria regression tests for E3005 and E3022), then 21 no-assertion tests were deleted under the first batch, 11 weak-assertion tests under the second, 2 under the third, 1 under the fourth, and 1353 under the fifth; net −388      |
| Number of test files           | 296                           | 285                                                                                                                | 11 entire files were retired in the fifth batch                                                                                                                                                                                                                         |
| Clause gate                    | 227 files (77%)               | 136 files after tightening; 808 entries                                                                            | The criterion was tightened from “the term appears” to “there is a section number `§<数字>`,” nearly halving the file count; the fifth batch retired 902 entries, and another 9 moved from “Keep” to pending verification after the sample audit was repealed in 0.6-19 |
| Incident-history signals       | 442 entries / 148 files       | 313 entries within the gate; three radii: test itself 7 / file header 291 (38 files) / entire file 1218 (79 files) | The 148 files in the 0.6-2 survey exceed even the current entire-file radius of 79 files; its vocabulary and scope were broader. This run strictly uses the four card-surface signals                                                                                   |
| Characterization strong signal | 1176 (34%) / strong 631 (18%) | Not measured                                                                                                       | Characterization is not one of the three gates; mixing it into the retirement conclusion would exceed the gate’s authority                                                                                                                                              |
| Weak assertions                | 473 (14%)                     | See the TSV “Assertion Summary” column                                                                             | The counting units differ: 0.6-2 counted patterns that asserted only `is_ok`/`is_some`; this run uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                         |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been substantially inflated**: under the old criterion, 2403
   entries were classified as “clause/Keep.” The sample audit measured a 50% mis-citation rate (95%
   interval 35%–65%)—“having a citation” and “the citation supporting the assertions” are different
   things, and the old criterion treated the former as the latter. (The sample audit was repealed
   and deleted in 0.6-19; its conclusion is retained; see “Repeal of the Sample Audit” below for the
   reason for deletion.)
2. **After tightening, approximately 1202 entries genuinely had clause support** (range 846–1557);
   the rest either need a pending-verification ticket or should have been classified through the
   incident-history/proof gates in the first place.
3. **The retirement surface is unrelated to the clause mis-citation surface**: the 136 candidates
   had no clause (no assertions/weak assertions). The first batch retired 21, the second retired 11,
   the generator fix added 1, the third batch subtracted 2, the 0.6-15 criterion fix subtracted 3,
   the redundant scan subtracted 1, the fourth batch subtracted 1, and the fifth batch subtracted
   1353 (using the mechanical rule “for the same symbol and result category, keep only the strongest
   test”), reducing the candidates to 61. The fifth batch’s retirements by gate were: clause 902 ·
   pending judgment 428 · proof 23 · incident history 0 · fail both gates 0—**not one entry from the
   incident-history gate or the zero-assertion line was removed**.
4. **The incident-history gate is the largest legitimate source of Keeps** (313 entries): it
   demonstrates that “pinning a real incident” is more reliable than “copying a line from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: retire 21 and keep 5 of the 26 “no-assertion” tests under
`src/frontend/core/types/eval/tests/`** (a single directory cluster; criterion = **all three gates
fail** under Part Seven of coding-rules: no clause gate, no incident-history gate, and no assertions
at all in the body). The item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a
decision table (delete 21 / keep 5); this page does not repeat the rationale and records only the
execution result.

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
- **5 kept** (the decision table could not identify replacement coverage, so they were kept under
  the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: retire 11 and keep 7 of the 18 “weak-assertion” tests in
`src/frontend/core/parser/pratt/tests/nud.rs`** (a single directory cluster = the pratt
prefix-parsing module; criterion = **all three gates fail** under Part Seven of coding-rules: no
clause gate, no incident-history gate, and the body contains only weak assertions such as
`is_some()` / `is_none()`—neither binding power nor the parse result is pinned).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion
increment,” not “no assertions”—every test classified for deletion identifies a **unit-level
replacement coverage test name in the same module**.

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
  `test_prefix_info_eof`—the item-by-item rationale is in the commit message (task 0.6, second
  test-retirement batch). There are two categories of reason for keeping them: **the proof gate
  holds** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  corresponding facts’ **only unit-level walkthrough points**, and the repository has no second unit
  test that observes them), and **the incident-history gate holds** (`break_removed` /
  `continue_removed` identify #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncates the function body when it encounters braces inside literals — fixed.**

The old implementation obtained the function body by balancing braces without distinguishing real
code from braces in string/character literals or comments. Such syntax is common in Rust source, so
it skewed the balance and truncated the function body: the body of `test_prefix_info_lbrace` was
once truncated to the end of the file, causing the “Assertion Summary” to capture the remainder of
the file (`matchesx11 assertx24 …`) and the test to be binned as “pending judgment” rather than
“retirement candidate”—**the wrong bin**.

Fix: add `mask_noncode`, replacing the contents of string literals / character literals / line
comments / block comments (nestable) / raw strings (`r"…"` / `r#"…"#` / `br"…"` / `cr#"…"#`) with
spaces (newlines are preserved as-is, so line and row counts do not change), then balance the
braces. **The mask is used only to locate function-body boundaries**; assertion statistics and the
incident-history gate still read the original text, and the criteria themselves have not been
relaxed. `--selftest` adds 4 cases (paired/unpaired braces in ordinary strings, braces in raw
strings and block comments, and braces in character literals), each followed by a sentinel test—the
old implementation found the wrong boundary in all 4 cases, while the new implementation finds all
of them correctly.

### 11 Tests Affected by the Same Bug

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (old implementation balancing literals vs. new implementation balancing after masking);
any test with different boundaries is affected. Of 3413 tests in the entire repository, the old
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

### Bin Differences Before and After the Fix: 2 Entries

For the other 9, **8 affected only the “Assertion Summary” column** (their bins were unchanged), and
**1 did not even change its summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, which contained no assertion terms). The 8 summary
changes are itemized in the commit message.

| Test Name                   | File                                          | Old Bin                             | New Bin                                     | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; neither the file header nor the body contains a `§` section number or issue/回归/缺陷/事故 ⇒ both the clause gate and incident-history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                                |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep             | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “回归 / 缺陷 / 事故,” falsely classifying it under the incident-history gate; the real function body contains no such terms ⇒ the incident-history gate no longer holds. The file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is matched, but it was not confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · incident history 314 → 313 · Keep 776 →
775 · pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104
→ 105. **The repository-wide `#[test]` count is unchanged (3413)**—this round changed only the
implementation of the criteria, not any tests.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: adjudicate the 5 retirement candidates under `src/middle/passes/codegen/tests/`,
retiring 2 and keeping 3.** (a single directory cluster = the tested module
`middle::passes::codegen`; criterion = **all three gates fail** under Part Seven of coding-rules.)

This batch retains the **keep criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests operate at
the process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—its function body is **word-for-word
    identical** to that of `test_global_slot_store_then_load_roundtrip` in the same file (after
    removing comments, only the function name differs): both use `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns a non-Void value, but the body never observes `execute_module`’s return value
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    a positive lookup (`lookup("a").is_some()`), a negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` is identical in shape to the inline `Symbol` in this
    test). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walking `scope.get(name)` layer by
    layer and returning `None` when not found) ⇒ this test adds zero criteria. Replacement coverage
    = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the only observation point for the path that
    “executes directly without going through serialization” (the serialization variant is another
    path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the
    `OperandResolver::to_reg` rejection branch where `id > 255` (the bytecode layer has separate
    overflow checks of its own and does not cover this function; no other case in the repository
    drives `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard
    would make it fail), not merely proof that it did not panic.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-19**; see “Generator Criterion Correction” below)

The census’s “delegated assertion” recognition pattern, `\b(assert|check)[A-Za-z_]*\s*\(`, could not
match helper names containing digits: `[A-Za-z_]*` does not include digits, so a call such as
`assert_slot_is_42(&interp)` was **not recognized as an assertion**— and 2 of the 5 candidates in
this batch were consequently and incorrectly binned as “no assertions at all in the body.”

After all 15 repository-wide “fail both gates” entries were reviewed (expanding helper names to
include digits and additionally recognizing the `match` + `panic!` form), **4 actually had
assertions**—3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does in fact assert). The other 11 truly contain no
assertions.

**Taking these 4 directly from the machine’s “fail both gates” category would have wrongly deleted
tests with criteria**—the batch avoided this through item-by-item human review; the generator-side
fix is described under “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **does not delete any test** (the repository-wide `#[test]` count
remains 3411); it changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “having no assertions at all in the body.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in one arm, so the `assert!` macro is not lexically visible (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but this form exists in the existing code). Recognition method: scan
   the expression from the `match` keyword to the first `{`, determine the block boundary by
   **balancing braces**, and count it only if `panic!(` appears inside the block. **The decision is
   made on masked lines**— braces in strings and comments do not participate in balancing, and
   `panic!` in comments is not treated as an assertion.

### Bin Differences: 3 Entries (Gate and Disposition Changed)

| Test Name                                           | File                                           | Old Bin                                | New Bin                             | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fail both gates / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fail both gates / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                   |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fail both gates / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization round-trip entry)                                                                                                                                                                                                         |

Another **77 entries changed only the “Assertion Summary” column** (their gate and disposition are
unchanged): most gained `match_panicxN` in the summary because their bodies contain the `match` +
`panic!` form, and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3,
`src/package/tests/cache.rs`: 1—helper names containing digits).

**The relaxation changes only the “fail both gates” category**: that category is the machine’s
**confident verdict** (no assertions at all in the body), and its criterion is a hard requirement;
“retirement candidate” is only a pool awaiting manual review, and the size of that pool is not a
verdict. Therefore, all other bins, including the weak-assertion pool, continue to use the original
criteria. The result: gates fail both 14 → 11 · pending judgment 923 → 926; dispositions retirement
candidate 103 → 100 · pending judgment 411 → 414.

### Item-by-Step Review of the 11 Remaining “Fail Both Gates” Entries

After all 11 repository-wide “fail both gates” entries were read and reviewed against the original
text, **all 11 truly contain no assertions** (including no `assert*` / `check*` helpers, no
`match` + `panic!` form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                       |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | Five `.expect(...)` calls, guaranteeing only that it does not crash                             | Truly no assertions (proves only that it did not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Truly no assertions                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` objects, obtains their contexts, and discards them                | Truly no assertions                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Truly no assertions                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Truly no assertions                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Truly no assertions                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Truly no assertions (proves only that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Truly no assertions (proves only that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Truly no assertions (proves only that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (within the wasm32 cfg gate)                            | Truly no assertions                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Truly no assertions                                     |

Of these, 5 (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as Keep in
the 0.6-11a decision table because **replacement coverage could not be identified**; this review
reached the same conclusion.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were selected by a fixed seed (20261107) from the 88 newly recognized assertions and
read against the original text to confirm that they really assert:

| Spot-Check Entry                                            | File                                                 | Assertions in the Original Text                                                                                                                     |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` assertions in the matching arm; `panic!("Expected AssocType")` if it does not match                                                |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; `panic!("expected InvalidPackage, got …")` if it does not match                         |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` comparisons of constraint types in the matching arm; `panic!("不是 Dynamic 变体…")` if it does not match                               |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; `panic!("Expected TokensDelta variant")` if it does not match                               |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` assertions checking the error code and message in the matching arm; `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: a `match` with no `panic!`, and `panic!` appearing only in a comment; neither
may be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

Revert the generator to the old implementation (`HELPER_RE` without digits + disabling `match` +
`panic!` recognition), and the newly added `--selftest` cases are **all red**, with exit code 1; the
new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores them as a
whole.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: retire 1 and keep 9 of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend’s test directory)** (a single directory
cluster; all three files are read together before adjudication: `tests/bytecode_load.rs`: 4 ·
`tests/weak.rs`: 2 · `executor/tests/debug.rs`: 4). Criteria = the **three gates** under Part Seven
of coding-rules; keep criterion = “a unit-level observation point can only be replaced by another
unit test; corpus/integration tests operate at the process-boundary layer”; **classification for
deletion must identify a concrete replacement coverage test name, and anything for which no
replacement can be identified or understood is classified as Keep**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and retrieval of `capture_stack`) and makes **strictly stronger** assertions: it asserts that the
  stack is nonempty and that `stack[0].function_name == "main"` (pinning the top position), whereas
  the listed test asserts only `stack.iter().any(|f| f.function_name == "main")` (any position is
  sufficient)—— the former being true necessarily implies the latter ⇒ zero criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each against the
  original text, each is the **only unit observation point** for some property (the two distinct
  load magic/version branches, the YXBC routing layer, both Weak Some/None sides, stepping with no
  frames, popping the stack in step_out, and an empty stack after running to completion); no
  replacement unit test could be identified ⇒ classified as Keep under the hard requirement. The
  item-by-item rationale is in the commit message (the decision table is not included on this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; one deletion = `git diff` counts `-#[test]` on
  1 line and `+#[test]` on 0 lines; the dominant test `test_capture_stack_during_execution` passes
  in isolation. Census: retirement candidate 99 → 98 · pending judgment 925 → 924 · clause 1713 ·
  incident history 313 · proof 447 · fail both gates 11 · pending verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: mechanically retire 1353 unit tests under the rule “for the same symbol and result
category, keep only the strongest test”** (only unit tests under `src/**/tests/**` were changed; not
one entry under the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without item-by-item argument)**:
  - Tested symbol = a repository symbol called by the test body (including one level of propagation
    through a helper in the same file); when multiple symbols are touched, classify by the **primary
    symbol** (the first repository call). Symbols are qualified by repository path and are not
    merged across modules by bare name.
  - Result category = concrete value / a particular error code (E code) / a particular variant match
    / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when strengths are equal, keep the first
    occurrence in the file.
  - **Keep** a test that simultaneously asserts multiple categories (making the primary category
    indeterminate); do not guess.
- **Three exceptions (not one was removed)**: ① names or comments identify `issue #`
  / 回归 / 缺陷 / 事故 (incident-history gate); ② a symbol has only one test (removing it would
  leave the symbol without a unit observation point); ③ `#[should_panic]` is the symbol’s only
  should_panic case. **0 entries were retired from the 313-entry incident-history gate or the
  11-entry “fail both gates” category.**
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counts `-#[test]`
  on 1353 lines and `+#[test]` on 0 lines. Census by gate (current values after the 0.6-19 repeal of
  the sample audit): clause 808 · incident history 313 · proof 424 · pending judgment 499 · fail
  both gates 11. Census by disposition, current values: Keep 737 · pending verification 1054 ·
  pending judgment 203 · retirement candidate 61. This batch’s retirements by gate were: clause 902
  · pending judgment 428 · proof 23 (0.6-19 reclassified 9 “audit-confirmed genuine support” entries
  as pending verification, so the current gate/disposition values differ from those at the fifth
  batch’s consolidation point).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions requiring a record**: 29 entries originally classified as “Keep” by
  the census were nevertheless deleted by this batch’s rule—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which were **domain-term** false positives such
  as `test_while_guard_scope_balanced`) and 6 audit-confirmed entries with genuine clause support.
  This batch followed the closed list of three card-surface exceptions and did not additionally
  protect these two categories; restoring them requires only filling them back in according to this
  page’s Keep/Delete comparison table.
- **Invalidity and repeal of the sample audit**: the 40-entry sample was drawn from the test pool
  with a fixed seed, and after the fifth batch 38 entries in the original sample no longer existed,
  so the audit’s `--check` always reported “missing 38 entries, extra 38 entries.” The sample audit
  was repealed and deleted in 0.6-19 (the script, data file, and the generator’s dependency on them
  were all removed); see “Repeal of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: the mechanism rollback from the 4.9.9 narrowing round—retire 28 tests deleted along
with the mechanism, while 4 prohibition criteria never entered the inventory.** This batch does not
use the three gates to decide what should be kept; instead, the tested mechanism was **rolled back
as a whole**: the criteria written for downstream ambiguity mechanisms (candidate-provider priority
/ candidate-signature comparison / owner-compatibility inference / IR-side named-argument fallback /
imported-name resolution-point E5006 prohibition) in the six rounds before 4.9.9 were retired along
with the mechanism— the mechanism no longer exists, so the tests have no subject. Such deletions are
registered as a “batch” under coding-rules 7.3 and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired as a
    whole—the file only existed in the intermediate 4.9.9 commit, and neither the parent commit nor
    that version’s inventory included it; after the prohibition was withdrawn, there was no subject
    to test, so this batch does not reduce the inventory.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, so the fixture’s behavior
    no longer holds); the same-named corpus-diff baseline entry was deleted in the same batch. The
    baseline is stated separately: **relative to direct parent commit `ac810e97`, 405 → 404 lines**
    (the intermediate state had included the fixture); **relative to the pre-4.9.9 baseline
    `08ccacc5`, 403 → 404 lines** (+1 base fixture `named-args-cross-unit-method`; the retired
    `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **incident-history gate** (they pin a real defect
  registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time parameter
  name, leaving `E1014 available` empty). Of the 28 retired entries, the mechanism criteria added in
  the first six rounds were mostly under the incident-history gate, but the reason for this batch’s
  deletion **is not the three gates** (it is not a judgment that they were worthless); the tested
  mechanism was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver + 5 integration) are retained
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable under the public syntax and is a
  defensive guard that the unit test exists solely to prevent accidental deletion).
- **Figures** (after this batch’s regeneration): repository-wide `#[test]` 2680 entries / 334 files;
  previous inventory 2688 entries → current tree 2680 entries (−8); the current tree has 1 entry
  absent from the old table, and the old table has 9 entries absent from the current tree; 0
  same-key rows changed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` rolls it back as a whole.

## Repeal of the Sample Audit (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the “actual support rate” of clause citations, but
after 0.6-18 the keep rule no longer considers citations (changed to “for the same symbol and result
category, keep only the strongest test,” reducing the test pool from 3408 to 2055). Of the original
40 samples, 38 no longer exist, so the audit’s `--check` always reported “missing 38 entries, extra
38 entries”—keeping it would only produce a continuous stream of alarms. Therefore, it was
**repealed and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one reproducing the 40-entry
sample with a fixed seed) and its JSON data file (the 40 item-by-item decisions and rationales).

**The generator’s dependency was removed at the same time**: the generator originally read that JSON
and classified “audit-confirmed genuine support” as “clause gate + Keep”; that branch has been
deleted—**clause citations no longer have an “audit-confirmed” category** and all fall under “clause
/ pending verification.”

**Distribution change** (none of the repository-wide 2055 `#[test]` entries was changed; the TSV was
regenerated): Keep 746 → 737 (−9: the 9 entries previously classified as Keep because the audit
confirmed genuine support fell back to pending verification); pending verification 1045 → 1054; by
gate: clause 811 → 808, pending judgment 496 → 499 (all others unchanged: incident history 313 ·
proof 424 · fail both gates 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` rolls it back as a whole.

## Reruns and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-checks (does not scan the repository)
```

The generator performs only lexical determination, and its boundaries are stated faithfully:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test’s assertion is hidden in a helper whose name does not begin with either prefix, it will be
  misclassified as “no assertions”—the first 26 entries (21 retired / 5 kept) and second 18 entries
  (11 retired / 7 kept) were all manually reviewed function body by function body.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/character literals and comments skew the balance, truncating the
  function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was once truncated
  to the end of the file, and the “Assertion Summary” captured the remainder of the file, binning it
  as “pending judgment” rather than “retirement candidate.” The generator now masks non-code regions
  (string/character literals / line comments / block comments / raw strings) before balancing; see
  “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so a call such as
  `assert_slot_is_42(&interp)` was not recognized as an assertion—a test containing such a call
  would be misclassified as “having no assertions at all in the body.” At the time, 4 of the 15
  repository-wide “fail both gates” entries actually had assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion is now relaxed to `[A-Za-z0-9_]*`, and `match` + `panic!` form
  recognition has been added; see “Generator Criterion Correction” below.
- **The proof gate is not decided**: any test that “fails both gates” is classified only as “pending
  judgment” or “retirement candidate”; the generator never declares that it “should be deleted.”
- **No cross-file deduplication**: completely duplicate tests are not identified in this table
  (0.6-2 measured only 1%, which does not constitute a retirement surface).
- **All clause citations are pending verification**: a verifiable section number in the file header
  only means that the test “maps to an identifiable clause”; it does not mean that the citation can
  support the assertions. The machine does not decide whether it can, so even a clause-gate match
  only reaches “pending verification” and must be manually reviewed before it can be kept.

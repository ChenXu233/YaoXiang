---
title: 'Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list plus retirement records for each batch'
---

# Test Three-Gate Census (Prerequisite for the 0.6 Major Cleanup)

Prerequisite material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce a rerunnable per-test decision table. A
sample audit of the clause gate (40 entries) once measured the proportion of entries that cited a
clause but could not support their assertions, and the criteria were **tightened accordingly**; that
audit was deprecated and deleted in 0.6-19. **This page and the generator itself are read-only and
do not modify tests**; test retirement is performed in batches (one commit per batch, fully
revertible with `git revert`), and the results are recorded in the batch-retirement subsections and
commit messages below.

Outputs:

| Output                              | Purpose                                                                          |
| ----------------------------------- | -------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (3347 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                      |

## Criteria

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
| **Total**                                                                | **3347** (391 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                               | Meaning of a match                                                   |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | The first 25 lines of the file header contain a **verifiable clause entry**: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                          | The test maps to a clause that can be named explicitly               |
| History gate                      | The test body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                                  | The test pins down an incident that has actually occurred            |
| Proof gate                        | **Cannot be machine-judged** (“If it were replaced with another correct implementation, would it turn red?” requires human judgment). Therefore, anything that fails the first two gates is always classified as “pending judgment,” not automatically as “fails all gates”; the only exception is when the body contains **no assertions whatsoever** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | The only possible outcomes are “pending judgment” or “no assertions” |

Rationale for tightening: the 0.6-9 clause gate merely required the characters `§`/`RFC`/`SPEC` to
appear in the file header, so 2403 entries were classified as “Keep.” A stratified sample of 40 in
0.6-10 found that **half of the citations could not support their assertions** (50% miscitation
rate, 95% interval 35%–65%)—this measurement was the **direct reason for abandoning the rule of
keeping a test based on a citation alone**. After tightening, only the numbered-section form is
accepted, and **having a citation still does not mean the citation supports the assertions**—all
clause citations stop at “pending verification.” (This sample audit was deprecated and deleted in
0.6-19: as the test pool shrank through retirement, 38 entries in the original sample no longer
existed, and `--check` consistently reported “38 missing, 38 extra”; the conclusion is retained, but
the audit output is no longer maintained.)

Rationale for the file-header radius: this repository's convention is to write “回归背景：issue #N”
in the file header rather than repeat it in every test comment. Looking only at each test's own
comments would miss the history of the entire file (measured: 7 entries within the test's own radius
versus 291 within the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Status quo anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                     |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two sources are assigned this disposition: the history gate and the proof gate (spec-shaped directories / status quo anchor names)                                                     |
| Pending verification | The test cites a clause (with a section number, or citing an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | Both gates fail and the assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                        |
| Pending judgment     | Both gates fail, but strong assertions are present; the machine reaches no conclusion                                                                                                       |

## Distribution (Regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criteria, L3-1 identity switch, L3-2 display semantics and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                 | Count    |
| -------------------------------------------------------------------- | -------- |
| Clause (has a verifiable entry)                                      | 1214     |
| History                                                              | 653      |
| Proof (spec-shaped criterion surface / status quo anchor)            | 768      |
| Pending judgment (both gates fail; proof gate awaits human judgment) | 706      |
| Fails all gates (no assertions in the body)                          | 6        |
| **Total**                                                            | **2830** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1421** | 737 (+684)                        |
| Pending verification | 1552     | 1054 (+498)                       |
| Pending judgment     | 299      | 203 (+96)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3347** | 2055 (+1292)                      |

Keep breakdown: 1421 = proof gate 768 (spec-shaped criterion surface 702 + status quo anchors 66) +
history gate 653. File-level metric: among 391 test files, the **clause gate** covers **149**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
ingested table before 4.9.11 (2811), 19 entries were added (P0-a/S2/S3 representation-layer guards,
4 genuine hkt criteria, phantom arguments/conflict sets/field omission and other P3 criteria), and 0
were removed; renames are recalculated by matching the same name. The row count is 2830, with every
key recorded in the TSV.

The latest full regeneration (after the 4.9.11 type-representation consolidation) produced 2830 rows
and matches the current tree key by key (`--check` exits with 0).

### Two Criterion Changes at the 0.6-19 Snapshot

1. **Keep breakdown**: 737 = proof gate 424 (spec-shaped criterion surface 390 + status quo
   anchors 34) + history gate 313. Of the original 2897 entries, the 2121 that had been kept merely
   on the strength of a citation are now pending verification (after the 0.6-19 sample audit was
   deprecated, another 9 entries that had been classified as “audit-confirmed genuine support” were
   also moved to pending verification—clause citations no longer have an “audit-confirmed” tier).
2. **History gate 47 → 313**: these are not newly discovered histories, but **label realignment**.
   In 0.6-9, an entry that hit both the clause and history gates was recorded under the clause gate.
   After tightening, a clause hit no longer automatically means “Keep,” so these entries must be
   caught by the history gate, and their counts are folded into that gate. The total number kept is
   therefore unaffected (this batch of tests was also classified as “Keep” in 0.6-9).

File-level metric at the time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures are the baseline for the first-version comparison. The reasons for each
difference are listed below:

| Item                            | 0.6-2 Survey                  | This Round                                                                                                        | Reason for the Difference                                                                                                                                                                                                                                                                                                                                 |
| ------------------------------- | ----------------------------- | ----------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`       | 3443                          | 2055                                                                                                              | 2 entries were added after 0.6-2 (the check-criterion regression tests for E3005 and E3022), then 21 no-assertion tests were removed according to the first-batch list, 11 weak-assertion tests according to the second-batch list, 2 according to the third-batch list, 1 according to the fourth batch, and 1353 according to the fifth batch; net −388 |
| Number of test files            | 296                           | 285                                                                                                               | The fifth batch retired 11 entire files                                                                                                                                                                                                                                                                                                                   |
| Clause gate                     | 227 files (77%)               | 136 files after tightening; 808 entries                                                                           | The criterion was tightened from “the characters appear” to “there is a section number `§<number>`,” so the file count was nearly halved; the fifth batch retired 902 entries, and after the 0.6-19 sample audit was deprecated, another 9 entries moved from “Keep” to pending verification                                                              |
| History signals                 | 442 entries / 148 files       | 313 entries within the gate; three radii: test itself 7 / file header 291 (38 files) / whole file 1218 (79 files) | The 148 files in the 0.6-2 survey represent a broader scope than the current whole-file radius of 79 files, and its vocabulary/range is larger; this round strictly follows the four signals specified on the card                                                                                                                                        |
| Characterization strong signals | 1176 (34%) / strong 631 (18%) | Not tested                                                                                                        | Characterization is not one of the three gates; mixing it into the retirement conclusion would exceed the gate's authority                                                                                                                                                                                                                                |
| Weak assertions                 | 473 (14%)                     | See the “Assertion Summary” column in the TSV                                                                     | The counting units differ: 0.6-2 counted the pattern “asserts only is_ok/is_some,” whereas this round uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                                                                                                      |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: under the old criterion, 2403
   entries were classified as “clause/Keep.” The sample measurement found a 50% miscitation rate
   (95% interval 35%–65%)—“a citation” and “a citation that supports the assertions” are different
   things, and the old criterion treated the former as the latter. (This sample audit was deprecated
   and deleted in 0.6-19; the conclusion is retained. See “Sample Audit Abolition” below for the
   reason.)
2. **After tightening, approximately 1202 entries genuinely have clause support** (range 846–1557);
   the rest either require verification or should be judged under the history gate/proof gate in the
   first place.
3. **The retirement surface is unrelated to the clause-miscitation surface**: the 136 candidates had
   nothing to do with clauses (no assertions/weak assertions); the first batch retired 21 entries,
   the second batch retired 11, the generator correction added 1, the third batch removed 2, the
   0.6-15 criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1,
   and the fifth batch removed 1353 (under the mechanical rule “for the same symbol and result
   category, keep only the strongest entry”), leaving 61 candidates. The fifth-batch retirement
   count by gate was: clause 902 · pending judgment 428 · proof 23 · history 0 · fails all gates
   0—**not a single entry in the history gate or zero-assertion line was removed**.
4. **The history gate is the largest legitimate source of “Keep”** (313 entries): it demonstrates
   that “pinning down a real incident” is more reliable than “copying a sentence from an RFC.”

## First Retirement Batch (Executed, 2026-11-06)

**First batch: of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 kept** (a single directory cluster; criterion = **all three gates in Part Seven of
coding-rules fail**: no clause gate, no history gate, and no assertions in the body). The 0.6-11a
decision table provides the per-test decisions and “same-cell coverage” (21 deleted / 5 kept); this
page does not repeat the reasons and records only the execution result.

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
- **5 kept** (the decision table could not identify replacement coverage, so they were kept as
  required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Second Retirement Batch (Executed, 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 kept** (a single directory cluster = the pratt prefix-parsing module;
criterion = **all three gates in Part Seven of coding-rules fail**: no clause gate, no history gate,
and the body contains only weak assertions such as `is_some()` / `is_none()`—neither binding power
nor the parse result is pinned down).

The difference between this batch and the first must be made clear: these tests **do contain
assertions**; they are not empty tests. The reason for retirement is “all three gates fail + zero
criterion increment,” not “no assertions”—each deleted test names **a unit-level replacement
coverage test in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (pinning down the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—the reasons for each are recorded in the commit message (task 0.6, second
  test-retirement batch). There are two reasons for keeping them: the **proof gate holds** (the
  first three, along with `test_prefix_info_at` and `test_prefix_info_eof`, are the sole unit-level
  observation points for their respective facts, and the repository contains no second unit test
  that observes them), and the **history gate holds** (`break_removed` / `continue_removed`
  explicitly name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Generator Correction (0.6-13)

**`body_span` truncates the function body when it encounters braces inside literals — fixed.**

The old implementation found the function body by balancing braces and did not distinguish real code
from braces in string/character literals or comments. This form is common in Rust source code:
`tokenize("{")`, for example, skewed the balance and truncated the function body. The body of
`test_prefix_info_lbrace` was once truncated at the end of the file, causing the “Assertion Summary”
to pick up the remainder of the file (`matchesx11 assertx24 …`) and therefore to be placed in the
“pending judgment” bin rather than the “retirement candidate” bin—**a misclassification**.

Fix: add `mask_noncode`, first replacing the contents of string literals, character literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved as-is, so line numbers and line counts do not
change), and then balance the braces. **The mask is used only to find function-body boundaries**;
assertion statistics and the history gate still read the original source, and the criteria
themselves have not been loosened. `--selftest` gained 4 cases (paired and unpaired braces in
ordinary strings, braces in raw strings and block comments, and braces in character literals), each
followed by a sentinel test—the old implementation obtained the wrong boundary in all 4 cases, while
the new implementation obtains the correct boundary in all 4.

### Tests Affected by the Same Bug: 11 Entries

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced braces literally; the new implementation balances them
after masking). Any entry with different boundaries is affected. Among 3413 tests in the repository,
the old implementation obtained the wrong boundary for **11**:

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

### Binning Differences Before and After the Fix: 2 Entries

Of the other 9, **8 affect only the “Assertion Summary” column** (the bin is unchanged), and **1
does not change even the summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, which contained no assertion keyword). The 8 summary
changes are recorded individually in the commit message.

| Test Name                   | File                                          | Old Bin                             | New Bin                                     | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number and no issue/regression/defect/incident ⇒ both the clause gate and the history gate fail; the body contains only a weak assertion of the `is_some()` kind ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                         |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending verification**           | The old implementation truncated the body at the end of the file and absorbed text containing “regression / defect / incident,” falsely triggering the history gate; the real function body contains no such wording ⇒ the history gate no longer holds; the file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit but has not been confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · history 314 → 313 · Keep 776 → 775 ·
pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third Retirement Batch (Executed, 2026-11-07)

**Third batch: the 5 retirement candidates under `src/middle/passes/codegen/tests/` were judged
individually; 2 were retired and 3 kept.** (A single directory cluster = the
`middle::passes::codegen` module under test; criterion = **all three gates in Part Seven of
coding-rules fail**.)

This batch follows the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpus/integration tests operate at
the process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (only the function
    name differs after comments are removed): both consist of `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns non-Void, but the body never observes the return value from `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    a positive lookup (`lookup("a").is_some()`), a negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    entry). Looking up a name that was never inserted and looking up a name after it has been popped
    follow the same path in `SymbolScopeManager::lookup` (searching each layer with
    `scope.get(name)` and returning `None` when not found) ⇒ this entry adds zero increment.
    Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point for the path that does
    not use serialization to connect directly to execution (the serialization variant is a different
    path), and `assert_slot_is_42` asserts the concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit-level observation point for the
    `id > 255` rejection branch of `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no other case in the repository
    makes `to_reg` go out of range). `is_err()` is a discriminating assertion (removing the guard
    would make it fail), not merely proof that it did not panic.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criterion Correction” below)

The census's “delegated assertion” recognition pattern, `\b(assert|check)[A-Za-z_]*\s*\(`, **does
not match helper names containing digits**: because `[A-Za-z_]*` excludes digits, calls such as
`assert_slot_is_42(&interp)` are not recognized as assertions— so 2 of the 5 candidates in this
batch were incorrectly placed in the “no assertions in the body” bin.

After reviewing all 15 repository-wide “fails all gates” entries individually (allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 actually contain
assertions**: 3 use the numeric helpers above, and 1 is `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but this test does indeed assert). The remaining 11 genuinely
contain no assertions whatsoever.

**Directly removing these 4 based on the machine's “fails all gates” verdict would mistakenly delete
tests that contain criteria**—this batch avoided deletion through per-test human judgment; the
corresponding generator fix is described in “Generator Criterion Correction (0.6-15)” below.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots have been fixed: digits in helper names and the `match` + `panic!`
form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411); it
changes only how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so a test containing such a call was
   treated as “containing no assertions whatsoever.”
2. **Added the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the assertion is written
   in an arm, so the `assert!` macro is not visible lexically (test-specification rule 6.1 requires
   `assert!(matches!(...))`, but existing code contains this form). Recognition method: the block
   opened by the first `{` after the `match` keyword (while scanning the expression) is identified
   by **brace balancing**, and it counts only if `panic!(` appears inside the block. **The decision
   is made on masked lines**— braces in strings and comments do not participate in balancing, and
   `panic!` in comments is not recognized as an assertion.

### Binning Differences: 3 Entries (the gate and disposition changed)

| Test Name                                           | File                                           | Old Bin                                | New Bin                             | Basis                                                                                                                                                                                                                                                        |
| --------------------------------------------------- | ---------------------------------------------- | -------------------------------------- | ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, which the old pattern could not match; it is now recognized as an assertion                                                                                     |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Fails all gates / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization-round-trip entry)                                                                                                                                                                                                           |

Another **77 entries changed only the “Assertion Summary” column** (the gate and disposition are
unchanged): most summaries gained `match_panicxN` (the body contains the `match` + `panic!` form),
and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs`, 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The loosening changes only the “fails all gates” tier**: that tier is the machine's **certainty
verdict** (no assertions whatsoever in the body), and its criterion is a hard requirement;
“retirement candidate” is only a pool awaiting manual review, and the size of that pool is not a
verdict. Therefore, the weak-assertion pool and all other bins follow the original criteria. Result:
gates—fails all gates 14 → 11 · pending judgment 923 → 926; dispositions—retirement candidate 103 →
100 · pending judgment 411 → 414.

### Existing “Fails All Gates” Entries: Review of Each

After reading the original source of all 11 repository-wide “fails all gates” entries individually,
**all 11 genuinely contain no assertions whatsoever** (including no `assert*` / `check*` helper, no
`match` + `panic!` form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                           |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ----------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, which only guarantee that it does not crash                          | Genuinely no assertions (only proves that it did not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains the context, and discards it                   | Genuinely no assertions                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertions (only proves that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs the lsp / repl and discards them (inside the wasm32 cfg gate)                        | Genuinely no assertions                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                     |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were kept in the 0.6-11a
decision table because **no replacement coverage could be identified**; this review reaches the same
conclusion.

### Reverse Spot Check: Did the Loosening Go Too Far?

Five entries were selected with a fixed seed (20261107) from the 88 entries newly recognized as
containing assertions, and their original source was read to confirm that they really assert:

| Spot-Check Entry                                            | File                                                 | Assertion in the Original Source                                                                                                                    |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of a `match`, with `panic!("Expected AssocType")` if it does not match                                   |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` if it does not match                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type, with `panic!("不是 Dynamic 变体…")` if it does not match                             |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` if it does not match                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm validate the error code and message, with `panic!("不是 Disproved…")` if it does not match |

All 5 assert a concrete value or variant (replacing the implementation with another correct path
would make them fail)—**the loosening did not go too far**. The reverse controls were also added to
`--selftest`: a `match` without `panic!`, and `panic!` appearing only in a comment; neither may be
recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

After rolling the generator back to the old implementation (`HELPER_RE` without digits and `match` +
`panic!` recognition disabled), the newly added `--selftest` cases were **all red**, with exit code
1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the entire state.

## Fourth Retirement Batch (Executed, 2026-11-07)

**Fourth batch: of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter-backend test directories), 1 was retired and 9 kept**
(a single directory cluster; all three files were read in one pass before judgment:
`tests/bytecode_load.rs` 4 entries · `tests/weak.rs` 2 entries · `executor/tests/debug.rs` 4
entries). Criterion = **the three gates in Part Seven of coding-rules**; retention criterion = “a
unit-level observation point can only be replaced by another unit test; corpus/integration tests
operate at the process-boundary layer”; **a deletion must name a specific replacement coverage test;
if none can be named or the test cannot be understood, retain it**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and then retrieval of `capture_stack`), and its assertions are **strictly stronger**: it asserts
  that the stack is nonempty and that `stack[0].function_name == "main"` (pinning down the top
  position), whereas the listed test asserts only `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  criterion increment.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each original source,
  each is the **sole unit-level observation point** for some property (the two distinct branches for
  the load magic/version, the YXBC routing layer, the Some/None sides of Weak, stepping with no
  frames, popping the stack in step_out, and an empty stack after running to completion), and no
  unit test capable of replacing them could be identified ⇒ retain as required. The basis for each
  entry is recorded in the commit message (the decision table is not included on this page).
- **Figures**: repository-wide `#[test]` 3409 → 3408; 1 deletion = `git diff` counting `-#[test]` on
  1 line and `+#[test]` on 0 lines; the dominating test `test_capture_stack_during_execution` passes
  in isolation. Census: retirement candidate 99 → 98 · pending judgment 925 → 924 · clause 1713 ·
  history 313 · proof 447 · fails all gates 11 · pending verification 2121 · Keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Fifth Retirement Batch (Executed, 2026-11-07)

**Fifth batch: 1353 unit tests were retired in bulk under the mechanical rule “for the same symbol
and result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-test argument)**:
  - Symbol under test = a repository symbol called in the test body (including one level of
    propagation through a helper function in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository call). Symbols are qualified by
    repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong, retain the
    first one in the file.
  - When a test asserts multiple categories (making the primary category indeterminate), **retain
    it** and do not guess.
- **Three exceptions (not a single entry was removed)**: ① the name or a comment explicitly names
  `issue #` / regression / defect / incident (history gate); ② a symbol has only one test (removing
  it would leave the symbol without a unit-level observation point); ③ `#[should_panic]` is the
  symbol's only should_panic case. Of the 313 history-gate entries and the 11 “fails all gates”
  entries, **0 were retired**.
- **Figures**: repository-wide `#[test]` 3408 → 2055; 1353 deletions = `git diff` counting
  `-#[test]` on 1353 lines and `+#[test]` on 0 lines. Census by gate (current values after the
  0.6-19 sample audit was deprecated): clause 808 · history 313 · proof 424 · pending judgment 499 ·
  fails all gates 11. Census by disposition (current values): Keep 737 · pending verification 1054 ·
  pending judgment 203 · retirement candidate 61. The retirement count for this batch by gate was:
  clause 902 · pending judgment 428 · proof 23 (0.6-19 moved 9 “audit-confirmed genuine support”
  entries to pending verification, so the current values by gate/disposition differ from those at
  the time the fifth batch was closed).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and structure fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries that the census had originally
  classified as “Keep” were nevertheless deleted by this batch's rule—23 status quo anchors (names
  containing unchanged/anchor/guard/preserve/baseline, many of which are false matches on **domain
  terms** such as “guard” and “preserves,” for example `test_while_guard_scope_balanced`) and 6
  entries with clause support confirmed by the audit. This batch followed the closed list of three
  exceptions specified on the card and did not additionally protect these two categories; to restore
  them, fill them back in using this page's keep/delete comparison table.
- **Failure and abolition of the sample audit**: the 40-entry sample was drawn from the test pool
  with a fixed seed, and after the fifth-batch retirement, 38 entries in the original sample no
  longer existed. The audit's `--check` therefore consistently reported “38 missing, 38 extra.” This
  sample audit was deprecated and deleted in 0.6-19 (the script, data file, and the generator's
  dependency on it were all removed); see “Sample Audit Abolition” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls it back as a whole.

## Sixth Retirement Batch (Executed, 2026-11-26)

**Sixth batch: mechanism rollback for the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, while 4 prohibition criteria had never landed.** This batch does not use the
three gates to decide what should be kept; instead, the mechanism under test was **rolled back as a
whole**: the criteria written in the first six rounds of 4.9.9 for the downstream ambiguity
mechanism (candidate-provider precedence / candidate-signature comparison / owner-compatibility
inference / IR-side named-argument fallback / import-name resolution point E5006 prohibition) were
retired along with the mechanism—the mechanism no longer exists, so the tests have no subject. Such
deletions are recorded as a “batch” under coding-rules 7.3 and do not enter the retirement-candidate
pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds and 1 alias-import named-argument
    criterion). The 2 retained entries pin down the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: the 4 E5006 prohibition criteria were retired as an
    entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit
    nor that version's ingested table included it; after the prohibition was withdrawn, there was no
    subject, so this batch does not subtract a row from the ingested table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture's
    behavior no longer holds); the corpus-difference baseline entry with the same name was deleted
    in the same batch. The baseline is stated separately: **relative to direct parent commit
    `ac810e97`, 405 → 404 lines** (the intermediate state had included this fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applied**: the 2 retained entries satisfy the **history gate** (they pin down a real
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time
  formal-parameter name, and `E1014 available` was empty); most of the 28 retired entries were
  originally history-gate entries, but the reason for deleting them was **not** the three gates (it
  was not a judgment that they lacked value); it was that the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` was retained; this form is unreachable under the public syntax, so it is a
  defensive guard, and the unit test merely prevents accidental deletion).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2680 entries / 334
  files; the previous ingested table had 2688 entries → the current tree has 2680 entries (−8); 1
  entry is in the current tree but not the old table, 9 entries are in the old table but not the
  current tree, and 0 entries with the same key had their contents recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls it back as a whole.

## Sample Audit Abolition (0.6-19)

**Criterion**: the sample audit (0.6-10) measured the true support rate of clause citations, but
after 0.6-18 the retention rule no longer examines citations (it changed to “for the same symbol and
result category, keep only the strongest entry,” reducing the test pool from 3408 to 2055). Of the
original 40 sample entries, 38 no longer exist, so the audit's `--check` consistently reports “38
missing, 38 extra”—keeping it would only produce continuous alarms. Therefore, it was **deprecated
and deleted**.

**What was deleted**: the sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (40 per-entry decisions and bases).

**Synchronizing the generator**: the generator previously read this JSON and classified
“audit-confirmed genuine support” as “clause gate + Keep”; that branch has been removed—**clause
citations no longer have an “audit-confirmed” tier** and are always classified as “clause / pending
verification.”

**Distribution changes** (not a single one of the repository-wide 2055 `#[test]` entries was
changed; the TSV was regenerated): Keep 746 → 737 (−9: the 9 entries previously confirmed by the
audit as genuinely supported moved back to pending verification); pending verification 1045 → 1054;
by gate: clause 811 → 808, pending judgment 496 → 499 (the others are unchanged: history 313 · proof
424 · fails all gates 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls it back as a whole.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: check whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical judgment, and its boundaries are stated honestly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not have either prefix, it is misclassified
  as “no assertions”—the first batch of 26 (21 retired / 5 kept) and the second batch of 18 (11
  retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in string/character literals and comments skew the balance and therefore
  truncate the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was
  once truncated at the end of the file, causing the “Assertion Summary” to pick up the remainder of
  the file and placing it in the “pending judgment” bin rather than the “retirement candidate” bin.
  It has now been changed to mask non-code regions (strings / character literals / line comments /
  block comments / raw strings) before balancing; see “Generator Correction” below.
- **“Delegated assertion” recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` has a `[A-Za-z_]*` that excludes digits, so calls such as
  `assert_slot_is_42(&interp)` are not recognized as assertions—tests containing such calls are
  misclassified as “containing no assertions whatsoever.” At the time, 4 of the repository's 15
  “fails all gates” entries actually contained assertions (3 numeric helpers + 1 `match` + `panic!`
  form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and recognition of the `match` +
  `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not judged**: every test that fails both other gates is classified only as
  “pending judgment” or “retirement candidate”; the generator never announces that it “should be
  deleted.”
- **No cross-file deduplication**: completely duplicate tests are not identified by this table
  (0.6-2 measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations are always pending verification**: a verifiable section number in the file
  header only means that the test maps to a clause that can be named explicitly; it does not mean
  that the citation supports the assertions. The machine does not judge whether the citation holds
  up, so even a clause-gate match stops at “pending verification” and must be verified by a human
  before it can be kept.

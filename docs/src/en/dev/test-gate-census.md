---
title: 'Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement-candidate list and retirement records for each batch'
---

# Three-Gate Test Census (Prerequisite for the 0.6 Major Cleanup)

Preparatory material for WBS 0.6 “Major Cleanup”: mechanically classify every `#[test]` in the
repository according to the **three gates (clause / history / proof)** in
[Part Seven of coding-rules](./coding-rules.md), and produce an item-by-item adjudication table that
can be rerun; a 40-item sample audit of the clause gate once measured the proportion of cases that
“cited a clause but could not support the assertion” and was therefore used to **tighten the
criteria**; that audit was repealed and deleted in 0.6-19. **This page and the generator itself are
read-only with respect to tests**; test retirement is executed in batches (one commit per batch,
revertible as a whole with `git revert`), and execution results are recorded in the retirement
subsections and commit messages below.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Item-by-item adjudication table (3644 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Scope

### Scan Scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Surface                                                                  | Count                |
| ------------------------------------------------------------------------ | -------------------- |
| Root-package lib (`src/`, including each module's `tests/` subdirectory) | 2194                 |
| `tests/integration`                                                      | 470                  |
| `tests/formatter_integration.rs`                                         | 52                   |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                |
| `tools/`                                                                 | 83                   |
| `benches/`                                                               | 9                    |
| **Total**                                                                | **3644** (403 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine Criteria                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Meaning When Matched                                            |
| --------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | A **verifiable citation** appears within the first 25 lines of the file header: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are evaluated together with the parent `mod.rs`                                                                                                                                                                                                               | The test maps to a specific, citable clause                     |
| History gate                      | The test function body, function doc comment, or **file header** (such as `//! 回归背景：issue #226`) names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                                              | The test pins down an incident that actually occurred           |
| Proof gate                        | **Cannot be judged mechanically** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that misses the first two gates always falls under “pending judgment” and is never automatically classified as “neither gate passed”; the sole exception is a body with **no assertions at all** (including no delegated `assert*`/`check*` helper, no `match` + `panic!` form, and no `#[should_panic]`) | Can only be classified as “pending judgment” or “no assertions” |

Rationale for tightening: the clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2403 entries were classified as “Keep”. A 40-item stratified sample in 0.6-10
measured that **half of the citations could not support their assertions** (mis-citation rate: 50%,
95% interval: 35%–65%)—this measurement was the **direct reason for abandoning “keep based on a
single citation.”** After tightening, only section-number forms are accepted, and **having a
citation still does not mean the citation supports the assertion**—all clause citations only reach
“pending verification”. (The sample audit was repealed and deleted in 0.6-19: as the test pool
shrank through retirements, 38 entries from the original sample no longer existed, and `--check`
consistently reported “38 missing, 38 extra”; the conclusion is retained, but the audit artifacts
are no longer maintained.)

Rationale for the file-header radius: this repository's convention is to put text such as
“regression background: issue #N” in the file header rather than repeat it in each test's comment;
looking only at each test's own comment would miss the entire file's history (measured: 7 entries
within the test's own radius, 291 within the file-header radius).

### Categories Never Retired

The following tests are **always classified as “Keep”** and never enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral-criteria
  surface);
- Tests under `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs`
  (spec-shaped and crossing the process boundary);
- Current-state anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition Semantics

| Disposition          | Meaning                                                                                                                                                                                                    |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two possibilities: the history gate matched, or the proof gate applies (spec-shaped criteria surface / current-state anchor name)                                                                     |
| Pending verification | Cites a clause (with a section number, or citing only an entire RFC without a section number), but the citation has not been manually confirmed—it must be verified by a human before the test can be kept |
| Retirement candidate | Misses both gates and its assertion surface contains only weak assertions (or no assertions)—a candidate is not a verdict; the proof gate still requires manual review                                     |
| Pending judgment     | Misses both gates but has strong assertions; the machine gives no verdict                                                                                                                                  |

## Distribution (Current TSV)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> verified by `--check`; do not edit them manually.

| Gate                                                                 | Count    |
| -------------------------------------------------------------------- | -------- |
| Clause (has a verifiable citation)                                   | 1379     |
| History                                                              | 672      |
| Proof (spec-shaped criteria surface / current-state anchor)          | 864      |
| Pending judgment (misses both gates; proof gate awaits human review) | 723      |
| Neither gate passed (no assertions in the body)                      | 6        |
| **Total**                                                            | **3644** |

| Disposition          | Count    | Compared with 0.6-19 (2026-11-07) |
| -------------------- | -------- | --------------------------------- |
| Keep                 | **1536** | 737 (+799)                        |
| Pending verification | 1732     | 1054 (+678)                       |
| Pending judgment     | 301      | 203 (+98)                         |
| Retirement candidate | 75       | 61 (+14)                          |
| **Total**            | **3644** | 2055 (+1589)                      |

Keep structure: 1536 = proof gate 864 (spec-shaped criteria surface 775 + current-state
anchors 89) + history gate 672. File-level tally: among 403 test files, the **clause gate covers
159**.

Current full regeneration: 3644 entries across 403 test files; per-key records are in the TSV, and
`--check` verifies that this page matches the current tree.

### Two Criteria Changes at the 0.6-19 Tightening Point

1. **Keep structure**: 737 = proof gate 424 (spec-shaped criteria surface 390 + current-state
   anchors 34) + history gate 313. The 2121 entries among the original 2897 that were kept “on the
   strength of a single citation” now fall under pending verification (after 0.6-19 repealed the
   sample audit, the 9 entries previously kept because the “audit confirmed genuine support” also
   moved to pending verification—clause citations no longer have an “audit-confirmed” tier).
2. **History gate 47 → 313**: this is not newly added history, but **label realignment**—in 0.6-9,
   entries that matched both the clause and history gates were recorded under the clause gate; after
   tightening, a clause match no longer automatically means “Keep,” so these entries had to be
   caught by the history gate, and their counts were folded into history. The total number kept is
   therefore unaffected (this batch was also kept in 0.6-9).

File-level tally at that time: among 285 test files, **136** had a verifiable section number in the
file header (the old 0.6-9 criterion covered 221).

## Reconciliation Between the 0.6-19 Snapshot and the 0.6-2 Survey

The 0.6-2 survey figures form the first comparison baseline. The reasons for each difference are
listed individually:

| Item                               | 0.6-2 Survey                  | This Census                                                                                                                              | Reason for the Difference                                                                                                                                                                                                                                                                                                               |
| ---------------------------------- | ----------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All repository `#[test]` functions | 3443                          | 2055                                                                                                                                     | 2 were added after 0.6-2 (check-criteria regression tests for E3005 and E3022); 21 no-assertion tests were removed according to the first-batch list, 11 weak-assertion tests according to the second-batch list, 2 according to the third-batch list, 1 according to the fourth batch, and 1353 according to the fifth batch; net −388 |
| Number of test files               | 296                           | 285                                                                                                                                      | 11 whole files left during the fifth batch                                                                                                                                                                                                                                                                                              |
| Clause gate                        | 227 files (77%)               | 136 files after tightening; 808 entries                                                                                                  | The criterion was tightened from “the token appears” to “a section number `§<number>` is present,” nearly halving the file count; the fifth batch retired 902 entries, and 9 more moved from “Keep” to pending verification after the 0.6-19 repeal of the sample audit                                                                 |
| History signals                    | 442 entries / 148 files       | 313 entries within the gate; three radii: 7 within the test itself / 291 in file headers (38 files) / 1218 across whole files (79 files) | The 148 files in the 0.6-2 survey were broader than the 79 files under this census's whole-file radius, and its vocabulary/scope were broader; this census strictly uses the four criteria-card signals                                                                                                                                 |
| Characterization strong signals    | 1176 (34%) / strong 631 (18%) | Not assessed                                                                                                                             | Characterization is not one of the three gates; mixing it into retirement conclusions would exceed the gates' authority                                                                                                                                                                                                                 |
| Weak assertions                    | 473 (14%)                     | See the TSV “assertion summary” column                                                                                                   | The counting units differ: 0.6-2 counted patterns that only assert `is_ok`/`is_some`; this census uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                                                                          |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2403
   entries were classified as “clause/Keep,” and the sample audit measured a 50% mis-citation rate
   (95% interval: 35%–65%)—“having a citation” and “having a citation that supports the assertion”
   are different things, and the old criterion conflated them. (The sample audit was repealed and
   deleted in 0.6-19; the conclusion is retained. See “Repeal of the Sample Audit” below for the
   reason for deletion.)
2. **After tightening, approximately 1202 entries truly have clause support** (range: 846–1557); the
   rest either need pending verification or should have been judged through the history/proof gates
   in the first place.
3. **The retirement surface is unrelated to the clause mis-citation surface**: the 136 candidates
   had no clause basis (no assertions/weak assertions); the first batch retired 21, the second batch
   retired 11, the generator correction added 1, the third batch removed 2, the 0.6-15 criterion
   correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and the fifth
   batch removed 1353 (using the mechanical rule “for the same symbol and result category, keep only
   the strongest entry”), reducing the candidates to 61. The fifth-batch retirement count by gate
   was: clause 902 · pending judgment 428 · proof 23 · history 0 · neither gate passed 0—**not a
   single history-gate or zero-assertion entry was removed**.
4. **The history gate is the largest legitimate source of “Keep”** (313 entries): it demonstrates
   that “pinning down one real incident” is more reliable than “copying a sentence from an RFC.”

## First-Batch Retirement (Executed, 2026-11-06)

**First batch: of the 26 “no assertions” tests under `src/frontend/core/types/eval/tests/`, 21 were
retired and 5 were kept** (a single directory cluster; criterion = all **three gates fail**
according to Part Seven of coding-rules: no clause gate, no history gate, and no assertions in the
body). The item-by-item decisions and “same-cell coverage” are provided by the 0.6-11a adjudication
table (21 deleted / 5 kept); this page does not repeat the reasons and only records the execution
result.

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
- **5 kept** (the adjudication table could not identify alternative coverage, so they were kept
  under the hard requirement): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Second-Batch Retirement (Executed, 2026-11-06)

**Second batch: of the 18 “weak assertions” tests in `src/frontend/core/parser/pratt/tests/nud.rs`,
11 were retired and 7 were kept** (a single directory cluster = the Pratt prefix-parsing module;
criterion = all **three gates fail** according to Part Seven of coding-rules: no clause gate, no
history gate, and the body contains only weak assertions such as `is_some()` / `is_none()`—it does
not pin associativity or the parse result).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “all three gates fail + zero criterion delta,”
not “no assertions”—each deleted entry identifies a **unit-level alternative-coverage test in the
same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. Every
  alternative-coverage entry follows the **same** `parse_expression → parse_prefix → prefix_info`
  path and makes stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, and `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message (task 0.6, second test-retirement batch) for the
  item-by-item reasons. The reasons fall into two categories: **the proof gate applies** (the first
  three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the **only unit-level
  observation points** for their corresponding facts, and no second unit test in the repository
  observes them); and **the history gate applies** (`break_removed` / `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Generator Correction (0.6-13)

**`body_span` truncates a function body when it encounters braces inside literals — fixed.**

The old implementation obtained the function body by balancing braces and did not distinguish real
code from braces in string/character literals or comments. Forms such as `tokenize("{")` are common
in Rust source, so balancing was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` had once been truncated to the end of the file, causing the “assertion
summary” to pick up the rest of the file (`matchesx11 assertx24 …`) and the entry to be classified
as “pending judgment” rather than “retirement candidate”—**a classification error**.

Fix: add `mask_noncode`, first replacing the contents of string literals / character literals / line
comments / block comments (which may be nested) / raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved as-is, so line numbers and line counts do not
change), and only then balance the braces. **The mask is used solely to locate function-body
boundaries**; assertion statistics and the history gate still read the original source, and the
criteria themselves have not been relaxed. `--selftest` now has 4 cases (paired/unpaired braces in
ordinary strings, braces in raw strings and block comments, and braces in character literals), each
followed by a sentinel test—the old implementation obtained the wrong boundary in all 4 cases, while
the new implementation obtains all of them correctly.

### Tests Affected by the Same Bug: 11 Entries

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced by literal braces vs. the new implementation balances
after masking); an entry is affected if the boundaries differ. Among all 3413 repository tests, the
old implementation obtained the wrong boundary for **11** entries:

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

### Classification Differences Before and After the Fix: 2 Entries

Of the other 9 entries, **8 affected only the “assertion summary” column** (their classification did
not change), and **1 did not even change its summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contains no assertion token). The 8 summary changes are listed item by item in the
commit message.

| Test Name                   | File                                          | Old Classification                  | New Classification                          | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --------------------------- | --------------------------------------------- | ----------------------------------- | ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending judgment / Pending judgment | Pending judgment / **Retirement candidate** | The actual function body contains only one weak assertion, `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number, issue/regression/defect/incident ⇒ both the clause gate and history gate fail, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                                       |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                      | Clause / **Pending verification**           | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” falsely matching the history gate; the actual function body contains no such text ⇒ the history gate no longer applies; the file header has verifiable citations (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate matches, but it has not been confirmed by the sample audit ⇒ pending verification |

The distribution changes accordingly: clause 1713 → 1714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2121 → 2122 · pending judgment 412 → 411 · retirement candidate 104 → 105.
**The repository-wide `#[test]` count is unchanged (3413)**—this round changes only the
implementation of the criteria, not any test.

## Third-Batch Retirement (Executed, 2026-11-07)

**Third batch: of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept after item-by-item adjudication.** (a single directory cluster = the
`middle::passes::codegen` module under test; criterion = all **three gates fail** according to Part
Seven of coding-rules.)

This batch follows the **keep criteria** established by the previous batch: a unit-level observation
point may only be replaced by another **unit test**; corpus/integration tests operate at the
process-boundary layer and cannot replace a unit-level observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **literally
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (apart from the
    function name after comments are removed): both use `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that “the `execute_module` entry
    path returns non-Void,” but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    body is a pure duplicate ⇒ zero criterion delta. Alternative coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    entry). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walk each layer's
    `scope.get(name)`; return `None` when not found) ⇒ this entry contributes zero increment.
    Alternative coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the **only observation point** for the path that
    “executes directly without serialization” (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the rejection
    branch where `OperandResolver::to_reg` receives `id > 255` (the bytecode layer has its own
    separate overflow checks and does not cover this function; no second case in the repository
    drives `to_reg` out of range). `is_err()` is a discriminating assertion (removing the guard
    makes it fail), not merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**; see “Generator Criterion Correction” below)

The census's “delegated assertion” recognition uses `\b(assert|check)[A-Za-z_]*\s*\(` and **cannot
match helper names containing digits**: `[A-Za-z_]*` does not include digits, so calls such as
`assert_slot_is_42(&interp)` are **not recognized as assertions**— as a result, 2 of the 5
candidates in this batch were mistakenly classified as “no assertions in the body.”

After reviewing all 15 repository entries classified as “neither gate passed” (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 actually contain
assertions**—3 use the numeric helpers above (`assert_slot_is_42`), and 1 is `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but it does in fact assert). The other 11 genuinely contain no
assertions.

**Removing these 4 directly according to the machine's “neither gate passed” classification would
incorrectly delete tests with criteria**—they were therefore not deleted until after item-by-item
human review in this batch; see “Generator Criterion Correction (0.6-15)” below for the
generator-side fix.

## Generator Criterion Correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **deletes no tests** (the repository-wide `#[test]` count remains 3411);
it only changes how the generator recognizes whether a body contains assertions.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing such calls were
   treated as “having no assertions in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is
   written in one arm, so the `assert!` macro is not lexically visible (test-specification rule 6.1
   requires `assert!(matches!(...))`, but existing code contains this form). Recognition method:
   scan the expression after the `match` keyword up to the first `{` to identify the opened block,
   determine the block boundary by **brace balancing**, and count it as an assertion only if
   `panic!(` appears inside the block. **The determination is performed on masked lines**— braces in
   strings and comments do not participate in balancing, and `panic!` inside comments is not treated
   as an assertion.

### Classification Differences: 3 Entries (Gate and Disposition Changed)

| Test Name                                           | File                                           | Old Classification                         | New Classification                  | Basis                                                                                                                                                                                                                                                      |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------------ | ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither gate passed / Retirement candidate | Pending judgment / Pending judgment | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was previously unrecognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither gate passed / Retirement candidate | Pending judgment / Pending judgment | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit and the old pattern could not match it; it is now recognized as an assertion                                                                                   |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither gate passed / Retirement candidate | Pending judgment / Pending judgment | Same as above (the serialization round-trip entry)                                                                                                                                                                                                         |

Another **77 entries changed only the “assertion summary” column** (their gate and disposition did
not change): most gained `match_panicxN` in the summary (the body contains the `match` + `panic!`
form), and 4 gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries;
`src/package/tests/cache.rs`: 1 entry—helper names containing digits).

**The relaxation changes only the “neither gate passed” tier**: that tier is the machine's
**confident verdict** (there is not a single assertion in the body), and its criterion is a hard
requirement; “retirement candidate” is merely a pool awaiting manual review, and the size of that
pool is not a verdict. All other classifications, including the weak-assertion pool, continue to use
the original criteria. Result: gates—neither gate passed 14 → 11 · pending judgment 923 → 926;
dispositions—retirement candidate 103 → 100 · pending judgment 411 → 414.

### Existing “Neither Gate Passed” Entries: 11 Item-by-Item Review Conclusions

After reading the source of all 11 repository entries classified as “neither gate passed,” **all 11
genuinely contain no assertions** (including no `assert*` / `check*` helper, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test Name                                       | File                                             | What the Body Actually Does                                                                     | Review Conclusion                                       |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, merely ensuring it does not crash                                    | Genuinely no assertions (only proves it does not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertions                                 |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer`s, obtains their contexts, and discards them                       | Genuinely no assertions                                 |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertions                                 |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained-alias `reduce` and discards the result                                       | Genuinely no assertions                                 |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential-alias `reduce` and discards the result                              | Genuinely no assertions                                 |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` on invalid content and discards the result                        | Genuinely no assertions (only proves it does not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertions (only proves it does not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertions (only proves it does not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                 |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                 |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as “Keep”
in the 0.6-11a adjudication table because **no alternative coverage could be identified**; this
review reaches the same conclusion.

### Reverse Sample: Did the Relaxation Go Too Far?

Five entries were read from the 88 entries newly recognized as assertions, using a fixed seed
(20261107), to confirm that they really assert:

| Sampled Entry                                               | File                                                 | Assertion in the Source                                                                                                           |
| ----------------------------------------------------------- | ---------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching `match` arm; otherwise `panic!("Expected AssocType")`                                      |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm; otherwise `panic!("expected InvalidPackage, got …")`                  |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type; otherwise `panic!("不是 Dynamic 变体…")`                           |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm; otherwise `panic!("Expected TokensDelta variant")`                        |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` calls in the matching arm verify the error code and message; otherwise `panic!("不是 Disproved…")` |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. Reverse controls were also added
to `--selftest`: a `match` with no `panic!`, and `panic!` appearing only in a comment; neither may
be recognized as an assertion.

### The Criteria Have Teeth (Developmental Proof)

Revert the generator to the old implementation (`HELPER_RE` without digits + `match` + `panic!`
recognition disabled), and the newly added `--selftest` cases all **fail red**, with exit code 1;
the new implementation passes them all.

### Rollback

The generator and census table are in the same commit; `git revert <sha>` restores the whole state.

## Fourth-Batch Retirement (Executed, 2026-11-07)

**Fourth batch: of the 10 retirement candidates in the directory cluster `src/backends/interpreter/`
(the interpreter backend's test directory), 1 was retired and 9 were kept** (a single directory
cluster; all three files were read in one pass: `tests/bytecode_load.rs` 4 entries · `tests/weak.rs`
2 entries · `executor/tests/debug.rs` 4 entries). Criterion = the **three gates** in Part Seven of
coding-rules; keep criteria = “a unit-level observation point may only be replaced by another unit
test; corpus/integration tests operate at the process-boundary layer”; **deletion must identify a
specific alternative-coverage test name, and if one cannot be identified or understood, the entry is
kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, one additional step,
  then obtain `capture_stack`), and its assertions are **strictly stronger**: it asserts that the
  stack is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack position),
  whereas the listed entry asserts only `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true necessarily implies the latter ⇒ zero criterion
  delta.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source, they are
  each the **only unit observation point** for a particular property (the distinct load
  magic-number/version branches, the YXBC routing layer, both Some/None sides of Weak, stepping with
  no frame, step_out popping the stack, and running to completion leaving the stack empty), and no
  alternative unit test could be identified ⇒ they are kept under the hard requirement. See the
  commit message for the item-by-item basis (the adjudication table is not included on this page).
- **Figures**: repository-wide `#[test]` count 3409 → 3408; 1 deletion = `-#[test]` 1 line and
  `+#[test]` 0 lines in the `git diff`; the dominant test `test_capture_stack_during_execution`
  passes in isolation. Census: retirement candidate 99 → 98 · pending judgment 925 → 924 · clause
  1713 · history 313 · proof 447 · neither gate passed 11 · pending verification 2121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Fifth-Batch Retirement (Executed, 2026-11-07)

**Fifth batch: 1353 unit tests were retired in bulk using the mechanical rule “for the same symbol
and result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single test on the E2E surface `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically applied, without item-by-item argument)**:
  - Tested symbol = a repository-internal symbol called in the test body (including one level of
    propagation through helper functions in the same file); when multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by repository-internal path and are not merged across modules by bare name.
  - Result category = concrete value / a particular error code (E code) / a particular variant match
    / ok only / err only / should_panic only.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong within a
    group, keep the one that appears first in the file.
  - **Keep** a test that simultaneously asserts multiple categories (when the primary category
    cannot be determined); do not guess.
- **All three exceptions were honored, with no entries removed under them**: ① the name or comment
  names `issue #` / regression / defect / incident (history gate); ② a symbol has only one test
  (removing it would leave the symbol with no unit observation point); ③ `#[should_panic]` and it is
  the symbol's only should_panic case. **0 entries were retired** from the 313 history-gate entries
  and the 11 “neither gate passed” entries.
- **Figures**: repository-wide `#[test]` count 3408 → 2055; 1353 deletions = `-#[test]` 1353 lines
  and `+#[test]` 0 lines in the `git diff`. Census (by gate, current values after the 0.6-19 repeal
  of the sample audit): clause 808 · history 313 · proof 424 · pending judgment 499 · neither gate
  passed 11. Census (by disposition, current values): keep 737 · pending verification 1054 · pending
  judgment 203 · retirement candidate 61. The fifth batch's retirement count by gate was: clause 902
  · pending judgment 428 · proof 23 (because 0.6-19 reclassified 9 entries that had been
  “audit-confirmed as genuinely supported,” the current gate/disposition values differ from those at
  the fifth batch's closing point).
- **Cleanup accompanying the deletions**: helper functions used only by deleted tests, imports that
  became invalid, and struct fields that became invalid were all removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-bounds deletions that must be recorded**: 29 entries originally classified as “Keep”
  by the census were nevertheless deleted by this batch's rules—23 current-state anchors (the name
  contains unchanged/anchor/guard/preserve/baseline, with many false matches on domain terms such as
  “guard” and “preserves,” for example `test_while_guard_scope_balanced`) and 6 audit-confirmed
  clauses with genuine support. This batch followed the closed list of three criteria on the card
  and did not provide additional protection for these two categories; to restore them, simply fill
  them back in according to this page's keep/delete comparison table.
- **Failure and repeal of the sample audit**: the 40-item sample was drawn from the test pool using
  a fixed seed; after the fifth batch, 38 entries from the original sample no longer existed, so the
  audit's `--check` consistently reported “38 missing, 38 extra.” The sample audit was repealed and
  deleted in 0.6-19 (the script, data file, and the generator's dependency on it were all removed);
  see “Repeal of the Sample Audit” below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit); `git revert <sha>` rolls back the whole batch.

## Sixth-Batch Retirement (Executed, 2026-11-26)

**Sixth batch: mechanism rollback for the 4.9.9 narrowing round—28 tests deleted along with the
mechanism were retired, and 4 prohibition criteria had never been checked in.** This batch does not
use the three gates to decide whether tests “should be kept”; instead, the mechanism under test was
**rolled back as a whole**: the criteria written for the downstream ambiguity mechanism in the first
six rounds of 4.9.9 (candidate-provider priority / candidate-signature comparison /
owner-compatibility reasoning / IR-side named-argument fallback / imported-name resolution point
E5006 prohibition) were retired along with the mechanism—the mechanism no longer exists, so the
tests have no object under test. These deletions are registered as a “batch” under coding-rules 7.3
and do not enter the retirement-candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 deleted: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired with
    the file—the file existed only in an intermediate 4.9.9 commit, and neither the parent commit
    nor that version's checked-in table included it; after the prohibition was withdrawn, there was
    no object under test, so this batch does not subtract any rows from the checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture's
    behavior no longer holds); the same-named corpus differential baseline entry was deleted in the
    same batch. Baseline accounting is stated separately: **relative to the direct parent
    `ac810e97`, 405 → 404 rows** (the intermediate state had contained this fixture); **relative to
    the pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture
    `named-args-cross-unit-method`; the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **history gate** (they pin the real defect
  registered in 4.9.9: cross-unit named arguments could not obtain declaration-phase parameter
  names, leaving `E1014 available` empty); among the 28 retired entries, most of the mechanism
  criteria added in the first six rounds had originally been history-gate entries, but the reason
  for deletion in this batch **is not the three gates** (it is not a judgment that they were
  worthless); the mechanism under test was rolled back.
- **Alternative coverage**: cross-unit named arguments with bare-name imports = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no alternative
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver-level + 5 integration-level) remain
  unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable under the public syntax and is a
  defensive guard, and the unit test prevents its accidental deletion).
- **Figures** (after regeneration for this batch): repository-wide `#[test]` count 2680 across 334
  files; the previous checked-in table had 2688 entries → the current tree has 2680 entries (−8);
  the current tree has 1 entry absent from the old table, the old table has 9 entries absent from
  the current tree, and 0 same-key rows have recomputed content.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit); `git revert <sha>` rolls back the whole batch.

## Repeal of the Sample Audit (0.6-19)

**Rationale**: the sample audit (0.6-10) measured the “true support rate of clause citations,” but
after 0.6-18 the keep rule no longer examines citations (it became “for the same symbol and result
category, keep only the strongest entry,” and the test pool shrank from 3408 to 2055). Of the
original 40 sampled entries, 38 no longer existed, so the audit's `--check` consistently reported
“38 missing, 38 extra”—keeping it would only produce continuous alarms. It was therefore **repealed
and deleted**.

**What was deleted**: the sample-audit script under `scripts/dev/` (the one that reproduced the
40-item sample using a fixed seed) and its JSON data file (40 item-by-item decisions and bases).

**The generator's dependency was removed in sync**: the generator previously read that JSON and
classified “audit-confirmed as genuinely supported” as “clause gate + Keep”; that branch has been
deleted—**clause citations no longer have an “audit-confirmed” tier** and always fall under “clause
/ pending verification.”

**Distribution changes** (all 2055 repository `#[test]` entries **remain unchanged**; the TSV has
been regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit as genuinely
supported moved back to pending verification); pending verification 1045 → 1054; by gate: clause 811
→ 808, pending judgment 496 → 499 (others unchanged: history 313 · proof 424 · neither gate passed
11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit); `git revert <sha>` rolls back the whole batch.

## Rerunning and Self-Checks

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two runs produce byte-for-byte identical output)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs lexical determination only, and its boundaries are stated accurately:

- **Delegated assertions are recognized only by name** (`assert*/check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks these two prefixes, it will be
  misclassified as “no assertions”—the first batch's 26 entries (21 retired / 5 kept) and the second
  batch's 18 entries (11 retired / 7 kept) have all had their function bodies manually reviewed.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator obtains a function body, it
  balances braces; braces in strings / character literals and comments throw the balancing off, so
  the function body was truncated—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`)
  had once been truncated to the end of the file, causing the “assertion summary” to pick up the
  rest of the file and be classified as “pending judgment” rather than “retirement candidate.” It
  now masks non-code regions (strings / character literals / line comments / block comments / raw
  strings) before balancing; see “Generator Correction” below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` does not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions—tests containing such calls were
  misclassified as “having no assertions in the body.” At the time, 4 of the repository's 15
  “neither gate passed” entries actually contained assertions (3 numeric helpers + 1 `match` +
  `panic!` form). The name portion has now been widened to `[A-Za-z0-9_]*`, and recognition of the
  `match` + `panic!` form has been added; see “Generator Criterion Correction” below.
- **The proof gate is not adjudicated**: any test that “misses both gates” only falls under “pending
  judgment” or “retirement candidate”; the generator never declares that it “should be deleted.”
- **No cross-file deduplication**: completely duplicate tests are not identified in this table
  (0.6-2 measured this at only 1%, so it does not constitute a retirement surface).
- **Clause citations are always pending verification**: a verifiable section number in the file
  header only means that “the test maps to a specific, citable clause”; it does not mean that the
  citation supports the assertion. The machine does not judge whether it does, so even a clause
  match only reaches “pending verification” and must be verified by a human before it can be kept.

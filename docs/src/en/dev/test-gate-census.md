---
title: 'Three-Gate Test Census'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a list of retirement candidates and retirement records for each batch'
---

# Three-Gate Test Census

This page mechanically classifies every `#[test]` in the repository according to the **three gates
(clause / history / proof)** in [Part Seven of coding-rules](./coding-rules.md), producing a
reproducible per-test decision table. **This page and the generator itself are read-only and do not
modify tests**; test retirement is performed in batches (one commit per batch, revertible as a whole
with `git revert`), and execution results are recorded in the retirement subsections below and in
commit messages.

Generated artifacts:

| Artifact                            | Purpose                                                                           |
| ----------------------------------- | --------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2,878 rows + header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                       |

## Scope

### Scan Scope

Every `.rs` file under `src/`, `tests/`, `benches/`, and `tools/` containing `#[test]`:

| Scope                                                                    | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **2,878** (359 files) |

### Machine Criteria for the Three Gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Meaning of a hit                                               |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------- |
| Clause gate (tightened in 0.6-10) | Within the first 25 lines of the file header, a **verifiable clause reference** appears: section-number form `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are considered together with their parent `mod.rs`                                                                                                                                                                                                    | The test maps to an identifiable clause                        |
| History gate                      | The test function body, function doc comment, or **file header** (`//! Regression context: issue #226`, for example) explicitly names a real failure: `issue #N` / regression / defect / incident                                                                                                                                                                                                                                                                     | The test pins an incident that has actually occurred           |
| Proof gate                        | **Cannot be determined mechanically** (“If it were replaced with another correct implementation, would it fail?” requires human judgment). Therefore, anything that misses the first two gates falls under “pending adjudication” and is not automatically classified as “neither passes”; the sole exception is **not a single assertion in the body** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | Only “pending adjudication” or “no assertions” can be assigned |

Rationale for tightening: The clause gate in 0.6-9 only required the file header to **contain
`§`/`RFC`/`SPEC`**, so 2,403 entries were classified as “keep”. The measured stratified sample of 40
entries in 0.6-10 showed that **half of the citations did not support the assertions** (mis-citation
rate 50%, 95% interval 35%–65%)— this measurement was the **direct reason for abandoning “keep based
on a citation alone.”** After tightening, only section-number forms are accepted, and **having a
citation still does not mean that the citation supports the assertion**—all clause references go no
further than “pending verification.” (The sampling audit was abolished and removed in 0.6-19: as the
audit pool shrank with test retirement, 38 entries from the original sample no longer existed, and
`--check` consistently reported “38 missing, 38 extra”; the conclusion is retained, but the audit
artifact is no longer maintained.)

Rationale for the file-header radius: This repository's convention is to put “Regression context:
issue #N” in the file header rather than repeating it in each test comment; looking only at comments
attached to individual tests would miss the history of an entire file (measured: 7 entries at the
test-local radius, 291 entries at the file-header radius).

### Categories That Are Never Retired

The following tests are **always classified as “keep”** and do not enter the retirement candidates:

- The corpora `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion surfaces);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and crossing the process boundary);
- Status anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` / `baseline`.

### Semantics of Disposition

| Disposition          | Meaning                                                                                                                                                                            |
| -------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                 | Only two cases: a history-gate hit, or the proof gate (spec-shaped directories / status-anchor names)                                                                              |
| Pending verification | Cites a clause (with a section number, or citing an entire RFC without one), but the citation has not been manually confirmed—it must be verified by a human before it can be kept |
| Retirement candidate | Misses both gates and has only weak assertions (or no assertions) in its assertion surface—a candidate is not a verdict; the proof gate still requires manual review               |
| Pending adjudication | Misses both gates but has strong assertions; the machine reaches no conclusion                                                                                                     |

## Distribution (Regenerated 2026-12-02; 4.9.9 narrowing round, batch 8.7, 4.9.10-L0, init test rewrite, bare type item batch, L3-1b S1, batch 7e, #593 criterion, L3-1 identity switch, L3-2 display criterion and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py`;
> `--check` validates them. Do not edit them manually.

| Gate                                                                     | Count     |
| ------------------------------------------------------------------------ | --------- |
| Clause (with a verifiable reference)                                     | 1,072     |
| History                                                                  | 631       |
| Proof (spec-shaped criterion surface / status anchor)                    | 585       |
| Pending adjudication (misses both gates; proof gate awaits human review) | 584       |
| Neither passes (no assertions in the body)                               | 6         |
| **Total**                                                                | **2,830** |

| Disposition          | Count     | Compared with 0.6-19 (2026-11-07) |
| -------------------- | --------- | --------------------------------- |
| Keep                 | **1,216** | 737 (+479)                        |
| Pending verification | 1,307     | 1,054 (+253)                      |
| Pending adjudication | 282       | 203 (+79)                         |
| Retirement candidate | 73        | 61 (+12)                          |
| **Total**            | **2,878** | 2,055 (+823)                      |

Structure of “keep”: 1,216 = proof gate 585 (spec-shaped criterion surface 526 + status
anchors 59) + history gate 631. File-level count: among 359 test files, the **clause gate** covers
**127**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
checked-in table before 4.9.11 (2,811), 19 entries were added (P0-a/S2/S3 representation-layer
guards, 4 true hkt criteria, ghost actual arguments/conflict sets/ignored fields, and other P3
criteria), and 0 were removed; renamed entries are recalculated by name. The row count is 2,830,
with every key recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2,830 rows,
key-for-key consistent with the current tree (`--check` exits 0).

### Two Changes in the Criteria at the 0.6-19 Tightening Point

1. **Structure of “keep”**: 737 = proof gate 424 (spec-shaped criterion surface 390 + status
   anchors 34) + history gate 313. Of the original 2,897 entries, the 2,121 that were “kept based on
   a single citation” now fall under pending verification (after the sampling audit was abolished in
   0.6-19, the 9 entries previously kept because the audit had “confirmed genuine support” also
   moved to pending verification—clause references no longer have an “audit-confirmed” tier).
2. **History gate 47 → 313**: These are not new history entries but **label reassignments**—under
   0.6-9, entries that hit both the clause and history gates were recorded as clause hits. After
   tightening, a clause hit no longer automatically resulted in “keep,” so the history gate had to
   catch these entries, and its count includes them. The total number kept is therefore unaffected
   (these tests were also kept in 0.6-9).

File-level count at the time: among 285 test files, **136** had a **verifiable section number in the
file header** (the old 0.6-9 criterion yielded 221).

## Reconciliation Between the 0.6-19 Point and the 0.6-2 Survey

The 0.6-2 survey figures are the first comparison baseline. The reasons for each difference are
listed below:

| Item                                    | 0.6-2 survey                   | Current                                                                                                   | Reason for the difference                                                                                                                                                                                                                                                             |
| --------------------------------------- | ------------------------------ | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| All `#[test]` entries in the repository | 3,443                          | 2,055                                                                                                     | 2 entries were added after 0.6-2 (the E3005 and E3022 check-criterion regression tests), then 21 no-assertion tests were deleted in the first batch, 11 weak-assertion tests in the second batch, 2 in the third batch, 1 in the fourth batch, and 1,353 in the fifth batch; net −388 |
| Number of test files                    | 296                            | 285                                                                                                       | The fifth batch retired 11 entire files                                                                                                                                                                                                                                               |
| Clause gate                             | 227 files (77%)                | 136 files after tightening; 808 entries                                                                   | The criterion was tightened from “the word appears” to “there is a section number `§<number>`,” nearly halving the file count; the fifth batch retired 902 entries, and another 9 moved from “keep” to pending verification after the sampling audit was abolished in 0.6-19          |
| History signals                         | 442 entries / 148 files        | 313 within the gate; three radii: test-local 7 / file header 291 (38 files) / whole file 1,218 (79 files) | The 148 files in the 0.6-2 survey were broader than the current whole-file radius of 79 files, and its vocabulary and scope were larger; the current implementation strictly uses the four signals specified by the card                                                              |
| Characterization-based strong signals   | 1,176 (34%) / strong 631 (18%) | Not evaluated                                                                                             | Characterization is not one of the three gates; mixing it into the retirement conclusion would exceed the gate's authority                                                                                                                                                            |
| Weak assertions                         | 473 (14%)                      | See the TSV “assertion summary” column                                                                    | The counting unit differs: 0.6-2 counted the pattern that asserts only `is_ok`/`is_some`; the current implementation uses lexical counting and distinguishes strong, weak, and delegated assertions                                                                                   |

## 0.6-19 Conclusion Summary (Historical)

1. **The clause gate had previously been significantly inflated**: Under the old criterion, 2,403
   entries were classified as “clause/keep.” The measured sample showed a 50% mis-citation rate (95%
   interval 35%–65%); a “citation” and a “citation that supports the assertion” are different
   things, but the old criterion treated the former as the latter. (The sampling audit was abolished
   and removed in 0.6-19; the conclusion is retained. See “Abolition of the Sampling Audit” below
   for the reason for its removal.)
2. **Approximately 1,202 entries genuinely had clause support after tightening** (range 846–1,557).
   The rest either await verified citations or should be adjudicated through the history gate/proof
   gate.
3. **The retirement surface was unrelated to clause mis-citations**: The 136 candidates were
   unrelated to clauses (no assertions/weak assertions); 21 were retired in the first batch and 11
   in the second batch, the generator correction added 1, the third batch removed 2, the 0.6-15
   criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1, and
   the fifth batch removed 1,353 (using the mechanical rule “for the same symbol and result
   category, keep only the strongest entry”), reducing the candidates to 61. The fifth batch's
   retirement count by gate was: clause 902 · pending adjudication 428 · proof 23 · history 0 ·
   neither passes 0—**not a single history-gate entry or zero-assertion entry was removed**.
4. **The history gate was the largest legitimate source of “keep”** (313 entries): it demonstrates
   that “pinning an actual incident” is more reliable than “copying a sentence from an RFC.”

## First Retirement Batch (Executed 2026-11-06)

**First batch: 21 of the 26 “no assertion” tests under `src/frontend/core/types/eval/tests/` were
retired and 5 were kept** (a single directory cluster; criterion = **none of the three gates in Part
Seven of coding-rules applies**: no clause gate, no history gate, and no assertions in the body).
The per-entry adjudication and “same-cell coverage” are given by the 0.6-11a decision table (delete
21 / keep 5). This page does not repeat the rationale and records only the execution result.

- **21 entries retired** (`normalizer.rs`: 2 + `reducer.rs`: 19): `test_normalizer_with_config`,
  `test_normalizer_evaluator`, `test_type_computer_register_alias`,
  `test_type_computer_compute_primitive`, `test_type_computer_set_context`,
  `test_type_computer_compute_type_var`, `test_type_computer_compute_list`,
  `test_type_computer_compute_tuple`, `test_type_computer_compute_fn`,
  `test_reducer_reduce_with_limit`, `test_unifier_different_types`,
  `test_unifier_substitution_after_unify`, `test_unifier_unify_option_same`,
  `test_unifier_unify_result_same`, `test_unifier_unify_dict_same`, `test_unifier_unify_set_same`,
  `test_unifier_unify_range_same`, `test_unifier_unify_arc_same`, `test_unifier_unify_weak_same`,
  `test_unifier_unify_enum_same`, `test_unifier_unify_struct_same`.
- **5 entries kept** (the decision table could not identify replacement coverage, so they were kept
  as required): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` reverts it as a whole.

## Second Retirement Batch (Executed 2026-11-06)

**Second batch: 11 of the 18 “weak assertion” tests in `src/frontend/core/parser/pratt/tests/nud.rs`
were retired and 7 were kept** (a single directory cluster = the Pratt prefix parser module;
criterion = **none of the three gates in Part Seven of coding-rules applies**: no clause gate, no
history gate, and only weak assertions such as `is_some()` / `is_none()` in the body—neither binding
power nor the parse result is pinned).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is “none of the three gates applies + zero
criterion increment,” not “no assertions”; every entry selected for deletion identifies a
**unit-level replacement coverage test in the same module**.

- **11 entries retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, as well as `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 entries kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the rationale of each entry (task 0.6, second
  test retirement batch). The reasons fall into two categories: **the proof gate applies** (the
  first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the sole unit-level
  walkthrough points for their corresponding facts, and no second unit test observes them), and
  **the history gate applies** (`break_removed` / `continue_removed` explicitly name #314).
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` reverts it as a whole.

## Generator Fix (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals—this has been
fixed.**

The old implementation balanced braces without distinguishing real code from strings, character
literals, or comments. Such forms as `tokenize("{")` are common in Rust source, so the balance was
skewed and the function body was truncated: the body of `test_prefix_info_lbrace` was once truncated
to the end of the file, causing the “assertion summary” to capture the remainder of the file
(`matchesx11 assertx24 …`) and the test to be bucketed as “pending adjudication” rather than
“retirement candidate”—a **misclassification**.

The fix adds `mask_noncode`, first replacing the contents of string literals, character literals,
line comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (preserving newlines, line numbers, and line counts), and only then balancing
braces. **The mask is used solely to find function-body boundaries**; assertion statistics and the
history gate still read the original source, and the criterion itself has not been relaxed.
`--selftest` adds 4 cases (paired and unpaired braces in ordinary strings, braces in raw strings and
block comments, and braces in character literals), each followed by a sentinel test—the old
implementation obtained the wrong boundary in all 4 cases, while the new implementation obtains all
of them correctly.

### Tests Affected by the Same Bug: 11

Counting method: Compare the **function-body boundaries before and after the fix** for each test in
each file (old implementation balancing braces directly vs. new implementation balancing them after
masking). Entries with different boundaries are affected. Among all 3,413 tests in the repository,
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

### Differences in Bucketing Before and After the Fix: 2

For the other 9, **8 affected only the “assertion summary” column** (the bucket did not change), and
**1 did not change even the summary** (`test_fstring_close_brace_escape_preserved_raw`: the old
implementation omitted the closing `}` line, and that line contained no assertion keyword). The 8
summary changes are listed individually in the commit message.

| Test name                   | File                                          | Old bucket                                  | New bucket                                      | Basis                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| --------------------------- | --------------------------------------------- | ------------------------------------------- | ----------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending adjudication / Pending adjudication | Pending adjudication / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and function body contain no § section number, issue/regression/defect/incident reference, and therefore neither the clause gate nor the history gate applies. The body contains only a weak assertion such as `is_some()`, so it is a retirement candidate (a candidate is not a verdict; the proof gate still requires manual review)                   |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | History / Keep                              | Clause / **Pending verification**               | The old implementation truncated the body to the end of the file and swallowed text containing “regression / defect / incident,” incorrectly classifying it under the history gate; the real function body contains no such wording, so the history gate no longer applies. The file header has verifiable entries (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012), so the clause gate applies, but it was not confirmed by the sampling audit ⇒ pending verification |

The distribution changed accordingly: clause 1,713 → 1,714 · history 314 → 313 · keep 776 → 775 ·
pending verification 2,121 → 2,122 · pending adjudication 412 → 411 · retirement candidate 104
→ 105. **The total number of `#[test]` entries in the repository is unchanged (3,413)**—this round
changed only the implementation of the criterion, not any tests.

## Third Retirement Batch (Executed 2026-11-07)

**Third batch: Of the 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were
retired and 3 were kept.** (A single directory cluster = one module under test:
`middle::passes::codegen`; criterion = **none of the three gates in Part Seven of coding-rules
applies**.)

This batch follows the **retention criterion** established by the previous batch: a unit-level
observation point can only be replaced by another **unit test**; corpora/integration belong to the
process-boundary layer and cannot replace a unit-level observation point.

- **2 entries retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **literally
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after removing
    comments, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the `execute_module` entry
    path returns a non-Void value, but the body never observes the return value of `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent was not implemented, and the
    function body is a pure duplicate ⇒ zero criterion increment. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file provides strict
    coverage: positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`),
    the `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` is identical in shape to the inline `Symbol` in this
    entry). “A name that was never inserted cannot be found” and “it cannot be found after being
    popped” follow the same path in `SymbolScopeManager::lookup` (walk `scope.get(name)` through
    each layer; if it is not found, return `None`) ⇒ zero increment for this entry. Replacement
    coverage = `test_scope_nesting`.
- **3 entries kept**:
  - `test_global_slot_store_then_load_roundtrip`—the sole observation point of the path that
    “bypasses serialization and connects directly to execution” (the serialization variant is a
    different path), and `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the sole observation point of the
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **sole** unit-level observation point of the
    rejection branch for `id > 255` in `OperandResolver::to_reg` (the bytecode layer has its own
    independent overflow checks and does not cover this function; no second test in the repository
    makes `to_reg` overflow). `is_err()` is a discriminating assertion (removing the guard would
    make it fail), not merely proof that it did not panic.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` reverts it as a whole.

### One Census Blind Spot Found in This Batch (**Fixed in 0.6-15**, see “Generator Criterion Fix” below)

The census's recognition of “delegated assertions” used `\b(assert|check)[A-Za-z_]*\s*\(`, which
**could not match helpers with digits in their names**: because `[A-Za-z_]*` does not include
digits, calls such as `assert_slot_is_42(&interp)` were not recognized as assertions— so 2 of the 5
candidates in this batch were incorrectly bucketed as “no assertions in the body.”

After all 15 “neither passes” entries were reviewed individually (by allowing helper names to
include digits and additionally recognizing the `match` + `panic!` form), **4 actually did contain
assertions**—3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires writing this as `assert!(matches!(...))`, but it does in fact assert). The other 11
genuinely contained no assertions.

**If those 4 had been removed directly based on the machine's “neither passes” result, tests with
criteria would have been mistakenly deleted**—the per-entry human review in this batch prevented
that; the generator-side fix is described in “Generator Criterion Fix (0.6-15)” below.

## Generator Criterion Fix (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **does not delete any test** (the repository still has 3,411 `#[test]`
entries); it changes only how the generator recognizes whether a body contains an assertion.

### What Was Fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing such calls were
   treated as having “not a single assertion in the body.”
2. **The `match` + `panic!` form was added**: `match <expr> { … panic!(…) … }`—the assertion is
   written in an arm, but the `assert!` macro is not visible lexically (test-specification rule 6.1
   requires writing it as `assert!(matches!(...))`, but this form exists in the existing code).
   Recognition method: scan from the `match` keyword to the first `{` (the expression), use **brace
   balancing** to determine the block boundary, and count it as an assertion only if `panic!(`
   appears inside the block. **The decision is made on masked lines**— braces in strings and
   comments do not participate in balancing, and `panic!` in a comment is not treated as an
   assertion.

### Differences in Bucketing: 3 (the gate and disposition changed)

| Test name                                           | File                                           | Old bucket                            | New bucket                                  | Basis                                                                                                                                                                                                                                                           |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | ------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The body is `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts a variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not adjudicate its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains digits, so the old pattern could not match it; it is now recognized as an assertion                                                                                         |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending adjudication / Pending adjudication | Same as above (the serialization round-trip entry)                                                                                                                                                                                                              |

Another **77 entries changed only the “assertion summary” column** (the gate and disposition did not
change): most summaries gained `match_panicxN` (the body contains a `match` + `panic!` form), and 4
gained `helperxN` (`src/driver/tests/manifest_error.rs`: 3 entries; `src/package/tests/cache.rs`: 1
entry—helper names containing digits).

**The relaxation changes only the “neither passes” tier**: this tier is the machine's **confident
verdict** (not a single assertion in the body), and its criterion is a hard requirement; a
“retirement candidate” is merely a pool awaiting manual review, and the size of that pool is not a
verdict. All other buckets, including the weak-assertion pool, follow the original criterion.
Result: gate “neither passes” 14 → 11 · pending adjudication 923 → 926; disposition retirement
candidate 103 → 100 · pending adjudication 411 → 414.

### Review of the Existing 11 “Neither Passes” Entries

After all 11 “neither passes” entries in the repository were reviewed individually in the original
source, **all 11 genuinely contained no assertions** (including no `assert*` / `check*` helpers, no
`match` + `panic!` form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                          |
| ----------------------------------------------- | ------------------------------------------------ | ----------------------------------------------------------------------------------------------- | ---------------------------------------------------------- |
| `test_run_bytecode_file_roundtrip`              | src/backends/interpreter/tests/bytecode_load.rs  | 5 calls to `.expect(...)`, which merely guarantee that it does not crash                        | Genuinely no assertion (only proves that it did not crash) |
| `test_normalizer_context`                       | src/frontend/core/types/eval/tests/normalizer.rs | Obtains the `context()` handle and discards it                                                  | Genuinely no assertion                                     |
| `test_type_computer_new_and_with_config`        | src/frontend/core/types/eval/tests/reducer.rs    | Constructs two `TypeComputer` instances, obtains the context, and discards it                   | Genuinely no assertion                                     |
| `test_type_computer_compute_type_ref`           | src/frontend/core/types/eval/tests/reducer.rs    | Computes `compute(TypeRef)` and discards the result                                             | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_with_alias_chain` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a chained alias `reduce` and discards the result                                       | Genuinely no assertion                                     |
| `test_reducer_reduce_type_ref_self_referential` | src/frontend/core/types/eval/tests/reducer.rs    | Performs a self-referential alias `reduce` and discards the result                              | Genuinely no assertion                                     |
| `test_document_symbol_items_invalid_code`       | src/lsp/handlers/tests/completion.rs             | Calls `document_symbol_items` with invalid content and discards the result                      | Genuinely no assertion (only proves that it did not panic) |
| `test_handle_formatting`                        | src/lsp/handlers/tests/formatting.rs             | Calls `handle_formatting` and discards the edits                                                | Genuinely no assertion (only proves that it did not panic) |
| `test_handle_range_formatting`                  | src/lsp/handlers/tests/formatting.rs             | Calls `handle_range_formatting` and discards the edits                                          | Genuinely no assertion (only proves that it did not panic) |
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl instances and discards them (inside the wasm32 cfg gate)                  | Genuinely no assertion                                     |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertion                                     |

Five of these (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as “keep”
in the 0.6-11a decision table because **no replacement coverage could be identified**; the
conclusion of this review agrees.

### Reverse Spot Check: Did the Relaxation Go Too Far?

Five entries were read in the original source from the 88 entries newly recognized as assertions,
using a fixed seed (20261107), to confirm that they really assert:

| Spot-check entry                                            | File                                                 | Assertion in the original source                                                                                                                      |
| ----------------------------------------------------------- | ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` assertions in the matching arm, with `panic!("Expected AssocType")` if it does not match                                             |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | `assert!(msg.contains("src/evil.yx"))` in the matching arm, with `panic!("expected InvalidPackage, got …")` if it does not match                      |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | `assert_eq!` in the matching arm compares the constraint type, with `panic!("不是 Dynamic 变体…")` if it does not match                               |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | `assert!(!delta.edits.is_empty())` in the matching arm, with `panic!("Expected TokensDelta variant")` if it does not match                            |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | Three `assert_eq!` / `assert!` assertions in the matching arm check the error code and message, with `panic!("不是 Disproved…")` if it does not match |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. Reverse controls were also added
to `--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment; neither
may be recognized as an assertion.

### The Criterion Has Teeth (Developmental Proof)

When the generator is rolled back to the old implementation (`HELPER_RE` without digits + disabling
`match` + `panic!` recognition), all the newly added `--selftest` cases **fail**, with exit code 1;
the new implementation passes them all.

### Rollback

The generator and census table are in the same commit, so `git revert <sha>` restores both as a
whole.

## Fourth Retirement Batch (Executed 2026-11-07)

**Fourth batch: Of the 10 “retirement candidates” in the directory cluster
`src/backends/interpreter/` (the interpreter backend's test directories), 1 was retired and 9 were
kept** (a single directory cluster, with all three files read before adjudication:
`tests/bytecode_load.rs`: 4 entries · `tests/weak.rs`: 2 entries · `executor/tests/debug.rs`: 4
entries). Criterion = the **three gates in Part Seven of coding-rules**; retention criterion = “a
unit-level observation point can only be replaced by another unit test; corpora/integration belong
to the process-boundary layer”; **deletion must identify a specific replacement coverage test name;
if one cannot be identified or understood, the entry must be kept**.

- **1 entry retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping` plus one step,
  followed by obtaining `capture_stack`), and its assertions are **strictly stronger**: it asserts
  that the stack is nonempty and that `stack[0].function_name == "main"` (pinning the top-of-stack
  position), whereas the listed entry asserts only `stack.iter().any(|f| f.function_name == "main")`
  (any position is sufficient) —the former being true necessarily implies the latter ⇒ zero
  criterion increment.
- **9 entries kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each one individually,
  each is the **sole unit-level observation point** of some property (the two load
  magic-number/version branches differ, as do the YXBC routing layer and the two Weak Some/None
  sides; there is also stepping with an empty frame, `step_out` popping the stack, and running to
  completion leaving the stack empty), and no replacement unit test could be identified ⇒ they were
  kept as required. See the commit message for the basis of each entry (the decision table is not
  included in this page).
- **Figures**: All `#[test]` entries in the repository 3,409 → 3,408; 1 entry selected for deletion
  = `git diff` counts `-#[test]` on 1 line and `+#[test]` on 0 lines; the dominator
  `test_capture_stack_during_execution` passed when run alone. Census: retirement candidate 99 → 98
  · pending adjudication 925 → 924 · clause 1,713 · history 313 · proof 447 · neither passes 11 ·
  pending verification 2,121 · keep 775.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` reverts it as a whole.

## Fifth Retirement Batch (Executed 2026-11-07)

**Fifth batch: 1,353 unit tests were retired in bulk using the mechanical rule “for the same symbol
and result category, keep only the strongest entry”** (only unit tests under `src/**/tests/**` were
changed; not a single entry on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (executed mechanically, without per-entry argument)**:
  - The symbol under test = a repository symbol called in the test body (including one layer of
    propagation through a helper function in the same file). When multiple symbols are reached,
    classify by the **primary symbol** (the first repository-internal call). Symbols are qualified
    by their in-repository path and are not merged across modules by bare name.
  - Result category = a concrete value / a particular error code (E code) / a particular variant
    match / only ok / only err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries in the same group are equally
    strong, keep the first one to appear in the file.
  - When a test asserts multiple categories (making the primary category indeterminate), **keep it**
    rather than guessing.
- **Three exceptions (not one was removed)**: ① a name or comment explicitly names `issue #` /
  regression / defect / incident (the history gate); ② a symbol has only one test (removing it would
  leave the symbol without a unit-level observation point); ③ `#[should_panic]` is the symbol's only
  should-panic case. The 313 history-gate entries and 11 “neither passes” entries had **0
  retirements**.
- **Figures**: All `#[test]` entries in the repository 3,408 → 2,055; 1,353 entries selected for
  deletion = `git diff` counts `-#[test]` on 1,353 lines and `+#[test]` on 0 lines. Census (by gate,
  current values after the 0.6-19 abolition of the sampling audit): clause 808 · history 313 · proof
  424 · pending adjudication 499 · neither passes 11. Census (by disposition, current values): keep
  737 · pending verification 1,054 · pending adjudication 203 · retirement candidate 61. The
  retirement count in this batch by gate was: clause 902 · pending adjudication 428 · proof 23
  (0.6-19 moved 9 entries “confirmed by the audit to have genuine support” to pending verification,
  so the current values by gate and disposition differ from those when the fifth batch was closed).
- **Cleanup accompanying the deletions**: Helper functions used only by deleted tests, along with
  imports and struct fields invalidated by the deletions, were also removed
  (`cargo clippy --all --all-features --all-targets -- -D warnings` produced 0 warnings).
- **Two out-of-scope deletions requiring a record**: There were 29 entries that the census
  originally classified as “keep” but that this batch's rule nevertheless deleted—23 status anchors
  (names containing unchanged/anchor/guard/preserve/baseline, including many false positives on
  **domain terms** such as “guard” or “preserves”, for example `test_while_guard_scope_balanced`)
  and 6 entries whose clause support had been confirmed by the audit. This batch followed the closed
  list of three exceptions on the card and did not additionally protect these two categories; to
  restore them, backfill using the keep/deletion comparison table on this page.
- **Failure and abolition of the sampling audit**: The 40-entry sample was drawn from the test pool
  using a fixed seed. After the fifth batch retired its entries, 38 entries from the original sample
  no longer existed, so the audit's `--check` consistently reported “38 missing, 38 extra.” The
  sampling audit was abolished and removed in 0.6-19 (the script, data file, and the generator's
  dependency on it were all removed); see “Abolition of the Sampling Audit” below.
- **Rollback**: The entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), so `git revert <sha>` reverts it as a whole.

## Sixth Retirement Batch (Executed 2026-11-26)

**Sixth batch: 28 tests removed along with their mechanism were retired in the 4.9.9 narrowing-round
rollback, while another 4 prohibition criteria had never been checked in.** This batch does not use
the three gates to decide whether a test “should be kept”; instead, the mechanism under test was
**rolled back as a whole**: the criteria written during the six preceding rounds for downstream
ambiguity mechanisms (candidate provider priority / candidate signature comparison / owner
compatibility inference / IR-side named-argument fallback / import-name resolution point E5006
prohibition) were retired along with the mechanisms—the mechanism no longer exists, so the tests
have no subject. These deletions are registered as a batch under coding-rules 7.3 and do not enter
the retirement candidate pool.

- **What was deleted**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 entries → 2 (28 deleted: 27 downstream
    mechanism criteria from the first six rounds and 1 alias-import named-argument criterion). The
    retained 2 entries pin the minimal fix for bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: the 4 E5006 prohibition criteria were retired with
    the entire file—the file existed only in an intermediate 4.9.9 commit, and neither the parent
    commit nor the checked-in table for that version included it; after the prohibition was
    withdrawn, there was no subject under test, so this batch does not subtract any rows from the
    checked-in table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate injection surface was rolled back, so the fixture's behavior
    no longer holds); the same-named corpus difference baseline entry was deleted in the same batch.
    The baseline criterion is stated separately: **relative to the direct parent commit `ac810e97`,
    405 → 404 lines** (the intermediate state had included the fixture); **relative to the pre-4.9.9
    baseline `08ccacc5`, 403 → 404 lines** (+1 base fixture `named-args-cross-unit-method`; the
    retired `alias-overload` never entered the final history).
- **Which gate applies**: The retained 2 entries = **history gate** (they pin a real defect
  registered in 4.9.9: cross-unit named arguments could not obtain the declaration-phase parameter
  name, and `E1014 available` was empty). Among the 28 retired entries, the criteria newly added
  during the first six rounds were mostly history-gate entries, but the reason for their deletion in
  this batch is **not** the three gates (they were not judged unworthy of keeping); rather, the
  mechanism under test was rolled back.
- **Replacement coverage**: Cross-unit named arguments for bare-name imports = the retained 2
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries) are
  retained unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the empty-name-table guard for
  `method_param_info` is retained; this shape is unreachable under the public syntax and is a
  defensive guard whose unit test prevents its deletion).
- **Figures** (after this batch was regenerated): All `#[test]` entries in the repository: 2,680
  across 334 files; the previous checked-in table had 2,688 entries → the current tree has 2,680
  entries (−8); the current tree has 1 entry absent from the old table, the old table has 9 entries
  absent from the current tree, and 0 rows with the same key had their content recalculated.
- **Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), so `git revert <sha>` reverts it as a whole.

## Abolition of the Sampling Audit (0.6-19)

**Criterion**: The sampling audit (0.6-10) measured the “true support rate” of clause citations, but
after 0.6-18 the retention rules no longer look at citations (they changed to “for the same symbol
and result category, keep only the strongest entry,” reducing the test pool from 3,408 to 2,055). Of
the original 40-entry sample, 38 entries no longer existed, so the audit's `--check` consistently
reported “38 missing, 38 extra”—keeping it would only produce a continuous stream of alerts. It was
therefore **abolished and removed**.

**What was deleted**: The sampling audit script under `scripts/dev/` (the one that reproduced the
40-entry sample using a fixed seed) and its JSON data file (the 40 per-entry decisions and their
bases).

**The generator's dependency was removed at the same time**: The generator previously read this JSON
and classified “audit-confirmed genuine support” as “clause gate + keep”; that branch has been
removed—**clause references no longer have an “audit-confirmed” tier** and always fall under “clause
/ pending verification.”

**Distribution change** (not one of the repository's 2,055 `#[test]` entries was changed; the TSV
was regenerated): keep 746 → 737 (−9: the 9 entries previously confirmed by the audit to have
genuine support moved back to pending verification); pending verification 1,045 → 1,054; by gate:
clause 811 → 808, pending adjudication 496 → 499 (the others are unchanged: history 313 · proof 424
· neither passes 11).

**Rollback**: The entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), so `git revert <sha>` reverts it as a whole.

## Rerun and Self-Check

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (two consecutive outputs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # Before CI/commit: whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-test (does not scan the repository)
```

The generator performs only lexical classification and states its limits explicitly:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name does not begin with these prefixes, it will be
  misclassified as having “no assertions”—the function bodies of the first batch's 26 entries (21
  retired / 5 kept) and the second batch's 18 entries (11 retired / 7 kept) were all reviewed
  manually.
- **Function-body boundaries (fixed in 0.6-13)**: When the generator obtains a function body, it
  balances braces; braces in string/character literals and comments skew that balance, so the body
  is truncated—the body of `test_prefix_info_lbrace` (which contains `tokenize("{")`) was once
  truncated to the end of the file, causing the “assertion summary” to capture the remainder of the
  file and the test to be bucketed as “pending adjudication” rather than “retirement candidate.” It
  now masks non-code regions (strings / character literals / line comments / block comments / raw
  strings) before balancing the braces; see “Generator Fix” below.
- **Recognition of “delegated assertions” (fixed in 0.6-15)**: The old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not include digits in `[A-Za-z_]*`, so calls such as
  `assert_slot_is_42(&interp)` were not recognized as assertions, and tests containing such calls
  were misclassified as having “not a single assertion in the body.” At the time, 4 of the
  repository's 15 “neither passes” entries actually contained assertions (3 numeric helpers + 1
  `match` + `panic!` form). The name portion has now been relaxed to `[A-Za-z0-9_]*`, and
  recognition of the `match` + `panic!` form has been added; see “Generator Criterion Fix” below.
- **The proof gate is not adjudicated**: Any test that “misses both gates” falls only under “pending
  adjudication” or “retirement candidate”; the generator does not declare “this should be deleted.”
- **No cross-file deduplication**: Exactly duplicated tests are not identified in this table (0.6-2
  measured them at only 1%, so they do not constitute a retirement surface).
- **Clause references always remain pending verification**: A verifiable section number in the file
  header only means that the test “maps to an identifiable clause”; it does not mean that the
  citation supports the assertion. The machine does not adjudicate whether it supports the
  assertion, so even a clause hit goes only to “pending verification” and must be verified by a
  human before it can be kept.

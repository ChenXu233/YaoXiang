---
title: 'Three-Gate Test Census'
description:
  'Mechanically classify every test in the repository according to the three gates in Part Seven of
  coding-rules, and provide a retirement candidate list and retirement records for each batch'
---

# Three-Gate Test Census

This page mechanically classifies every repository-wide `#[test]` according to the **three gates
(clause / incident history / proof)** in [Part Seven of coding-rules](./coding-rules.md), producing
a rerunnable per-test decision table. **This page and the generator itself are read-only and do not
modify tests**; test retirement is performed in batches (one commit per batch, revertible as a whole
with `git revert`), and the results are recorded in the retirement subsections and commit messages
below.

Generated artifacts:

| Artifact                            | Purpose                                                                                  |
| ----------------------------------- | ---------------------------------------------------------------------------------------- |
| `docs/src/dev/test-gate-census.tsv` | Per-test decision table (2,861 rows plus the header), in the same directory as this page |
| `scripts/dev/test-gate-census.py`   | Generator (rerunnable, supports `--check` and `--selftest`)                              |

## Criteria

### Scan scope

All `#[test]` functions in `.rs` files under `src/`, `tests/`, `benches/`, and `tools/`:

| Scope                                                                    | Count                 |
| ------------------------------------------------------------------------ | --------------------- |
| Root package lib (`src/`, including each module's `tests/` subdirectory) | 2,194                 |
| `tests/integration`                                                      | 470                   |
| `tests/formatter_integration.rs`                                         | 52                    |
| `tests/yx_runner.rs` / `tests/yx_multifile_runner.rs`                    | 2 / 1                 |
| `tools/`                                                                 | 83                    |
| `benches/`                                                               | 9                     |
| **Total**                                                                | **2,861** (357 files) |

### Machine criteria for the three gates

| Gate                              | Machine criterion                                                                                                                                                                                                                                                                                                                                                                                                                                   | Meaning of a hit                                             |
| --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------ |
| Clause gate (tightened in 0.6-10) | The first 25 lines of the file header contain a **verifiable clause** in section-number form: `§<number>` (including `RFC-<number> §<number>` and `SPEC §<number>`); files under `src/**/tests/` are examined together with their parent `mod.rs`                                                                                                                                                                                                   | The test maps to a clause that can be named explicitly       |
| Incident-history gate             | The test function body, function doc comment, or **file header** (`//! 回归背景：issue #226`, for example) names an actual failure: `issue #N` / 回归 / 缺陷 / 事故                                                                                                                                                                                                                                                                                 | The test pins an incident that has actually occurred         |
| Proof gate                        | **Cannot be machine-determined** ("Would it fail with another correct replacement implementation?" requires human judgment). Therefore, anything that misses the first two gates is always classified as "pending determination", not automatically as "neither passes"; the only exception is a body with **not a single assertion** (including no delegation to `assert*`/`check*` helpers, no `match` + `panic!` form, and no `#[should_panic]`) | It can only yield "pending determination" or "no assertions" |

Rationale for tightening: the 0.6-9 clause gate required only that the file header contain the
characters `§`/`RFC`/`SPEC`, so 2,403 entries were classified as "Keep". A 40-entry stratified
sample measured under 0.6-10 found that **half of the citations did not support the assertions**
(mis-citation rate: 50%, 95% interval: 35%–65%)— this measurement was the **direct reason for
abandoning the decision to keep a test based on a citation alone**. After tightening, only
section-number forms are accepted, and **having a citation still does not mean that the citation
supports the assertion**—clause citations always advance only to "pending verification". (The
sampling audit was deprecated and removed in 0.6-19: as the audit pool shrank with test retirement,
38 entries from the original sample no longer existed, so `--check` always reported "missing 38
entries, 38 extra entries"; the conclusion is retained, but the audit artifacts are no longer
maintained.)

Rationale for the file-header radius: this repository conventionally places text such as
"回归背景：issue #N" in the file header rather than repeating it in every test comment; looking only
at each test's own comment would miss the incident history of the entire file (measured: 7 entries
at the test's own radius, 291 entries at the file-header radius).

### Categories that are never classified for retirement

The following tests are **always classified as "Keep"** and do not enter the retirement-candidate
pool:

- Corpus tests under `tests/yaoxiang/**` and `tests/yaoxiang-multifile/**` (behavioral criterion
  surface);
- `tests/integration/**`, `tests/formatter_integration.rs`, and `tests/yx_runner*.rs` (spec-shaped
  and operating across a process boundary);
- Current-behavior anchors whose test names contain `unchanged` / `anchor` / `guard` / `preserv` /
  `baseline`.

### Disposition semantics

| Disposition           | Meaning                                                                                                                                                                                |
| --------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Keep                  | Only two reasons: an incident-history gate hit, or the proof gate (spec-shaped criterion surface / status-anchor name)                                                                 |
| Pending verification  | Cites a clause (with a section number, or citing an entire RFC without a section number), but the citation has not been confirmed by a human—it must be verified before it can be kept |
| Retirement candidate  | Misses both gates and the assertion surface contains only weak assertions, or no assertions—a candidate is not a verdict; the proof gate still requires human review                   |
| Pending determination | Misses both gates but contains strong assertions; the machine reaches no conclusion                                                                                                    |

## Distribution (regenerated 2026-12-02; 4.9.9 narrowing round, 8.7 batch, 4.9.10-L0, init test rewrite, D53 batch, L3-1b S1, 7e batch, #593 criterion, L3-1 identity switch, L3-2 display criteria and repair round 2)

> The figures in this section are generated from the TSV by `scripts/dev/test-gate-census.py` and
> validated by `--check`; do not edit them manually.

| Gate                                                                  | Count     |
| --------------------------------------------------------------------- | --------- |
| Clause (has a verifiable provision)                                   | 1,068     |
| Incident history                                                      | 630       |
| Proof (spec-shaped criterion surface / status anchor)                 | 585       |
| Pending determination (misses both gates; proof pending human review) | 572       |
| Neither passes (not a single assertion in the body)                   | 6         |
| **Total**                                                             | **2,830** |

| Disposition           | Count     | Compared with 0.6-19 (2026-11-07) |
| --------------------- | --------- | --------------------------------- |
| Keep                  | **1,215** | 737 (+478)                        |
| Pending verification  | 1,349     | 1,054 (+295)                      |
| Pending determination | 238       | 203 (+35)                         |
| Retirement candidate  | 59        | 61 (−2)                           |
| **Total**             | **2,861** | 2,055 (+806)                      |

Structure of "Keep": 1,215 = 585 proof-gate entries (526 on the spec-shaped criterion surface + 59
status anchors) + 630 incident-history-gate entries. File-level coverage: of 357 test files, the
**clause gate** covers **127**.

Regeneration reconciliation (after the 4.9.11 type-representation consolidation): relative to the
landed table before 4.9.11 (2,811), 19 entries were added (P0-a/S2/S3 representation-layer guards, 4
genuine hkt criteria, and P3 criteria for ghost arguments, conflict sets, ignored fields, etc.), 0
were removed, and renames were recomputed by matching names. The row count is 2,830, with every key
recorded in the TSV.

Latest full regeneration (after the 4.9.11 type-representation consolidation): 2,830 rows, matching
the current tree key by key (`--check` exits with code 0).

### Two changes in criteria at the 0.6-19 tightening point

1. **Structure of "Keep"**: 737 = 424 proof-gate entries (390 on the spec-shaped criterion surface +
   34 status anchors) + 313 incident-history-gate entries. The 2,121 entries among the original
   2,897 that had been "kept based on a single citation" are now pending verification (after the
   0.6-19 sampling audit was deprecated, the 9 entries previously kept because the audit had
   "confirmed genuine support" also moved to pending verification—there is no longer an
   "audit-confirmed" tier for clause citations).
2. **Incident-history gate 47 → 313**: this was not the addition of new incident history, but
   **relabeling**. In 0.6-9, an entry that hit both the clause and incident-history gates was
   recorded under the clause gate; after tightening, a clause hit no longer automatically resulted
   in "Keep", so these entries had to be caught by the incident-history gate instead, and their
   counts were folded into that gate. The total number kept was therefore unaffected (the tests in
   this batch were also classified as "Keep" under 0.6-9).

File-level criteria at the time: of 285 test files, **136** had a verifiable section number in their
file headers (the old 0.6-9 criterion covered 221).

## Reconciliation between the 0.6-19 snapshot and the 0.6-2 survey

The 0.6-2 survey figures form the first comparison baseline. The reasons for each difference are
listed individually:

| Item                           | 0.6-2 survey                   | This run                                                                                                                                               | Reason for the difference                                                                                                                                                                                                                                                                                       |
| ------------------------------ | ------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Repository-wide `#[test]`      | 3,443                          | 2,055                                                                                                                                                  | Two entries were added after 0.6-2 (check-criterion regression tests for E3005 and E3022), followed by the removal of 21 no-assertion tests under the first batch, 11 weak-assertion tests under the second batch, 2 under the third batch, 1 under the fourth batch, and 1,353 under the fifth batch; net −388 |
| Number of test files           | 296                            | 285                                                                                                                                                    | The fifth batch removed 11 entire files                                                                                                                                                                                                                                                                         |
| Clause gate                    | 227 files (77%)                | 136 files after tightening; 808 entries                                                                                                                | The criterion was tightened from "the characters appear" to "a section number `§<number>` is present", nearly halving the file count; the fifth batch retired 902 entries, and the 0.6-19 sampling-audit deprecation moved another 9 entries from "Keep" to pending verification                                |
| Incident signal                | 442 entries / 148 files        | 313 entries within the gate; three radii: 7 at the test's own radius / 291 at the file-header radius (38 files) / 1,218 across entire files (79 files) | The 148 files in the 0.6-2 survey cover more than the 79 files found by this run's entire-file radius because its vocabulary and scope were broader; this run strictly follows the four specified signals                                                                                                       |
| Characterization strong signal | 1,176 (34%) / strong 631 (18%) | Not measured                                                                                                                                           | Characterization is not one of the three gates; mixing it into the retirement conclusion would exceed the mandate                                                                                                                                                                                               |
| Weak assertions                | 473 (14%)                      | See the "assertion summary" column in the TSV                                                                                                          | The counting unit differs: 0.6-2 counted only patterns that assert `is_ok`/`is_some`; this run uses lexical counts and distinguishes strong, weak, and delegated assertions                                                                                                                                     |

## 0.6-19 conclusion summary (historical)

1. **The clause gate had previously been significantly overstated**: under the old criterion, 2,403
   entries were classified as "clause/Keep"; the measured mis-citation rate was 50% (95% interval
   35%–65%)—"having a citation" and "having a citation that supports the assertion" are different
   things, and the old criteria treated the former as the latter. (This sampling audit was
   deprecated and removed in 0.6-19; its conclusion is retained. See "Sampling audit deprecation"
   below for the reason for removal.)
2. **Approximately 1,202 entries genuinely had clause support after tightening** (range: 846–1,557);
   the rest either need pending verification or should have been classified through the
   incident-history or proof gates in the first place.
3. **The retirement surface was unrelated to the mis-cited-clause surface**: the 136 candidates were
   unrelated to clauses (no assertions/weak assertions); the first batch had already retired 21
   entries, the second batch 11, the generator correction added 1, the third batch removed 2, the
   0.6-15 criterion correction removed 3, the redundancy scan removed 1, the fourth batch removed 1,
   and the fifth batch removed 1,353 under the mechanical rule "for the same symbol and result
   category, keep only the strongest entry", leaving 61 candidates. Fifth-batch retirement volume by
   gate: clause 902 · pending determination 428 · proof 23 · incident history 0 · neither passes
   0—**not one incident-history-gate entry or zero-assertion entry was removed**.
4. **The incident-history gate was the largest legitimate source of "Keep"** (313 entries): it
   demonstrates that "pinning an actual incident" is more reliable than "copying a line from an
   RFC".

## First retirement batch (executed 2026-11-06)

**Batch 1: 21 of the 26 "no assertions" tests under `src/frontend/core/types/eval/tests/` were
retired, and 5 were kept** (a single directory cluster; criterion = all three gates in Part Seven of
coding-rules **fail**: no clause gate, no incident-history gate, and not a single assertion in the
body). The per-entry decisions and "same-cell coverage" are provided by the 0.6-11a decision table
(21 removed / 5 kept); this page does not repeat the rationale and records only the execution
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
- **5 kept** (the decision table could not identify replacement coverage, so the hard requirement is
  to keep them): `test_normalizer_context`, `test_type_computer_new_and_with_config`,
  `test_type_computer_compute_type_ref`, `test_reducer_reduce_type_ref_with_alias_chain`,
  `test_reducer_reduce_type_ref_self_referential`.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Second retirement batch (executed 2026-11-06)

**Batch 2: 11 of the 18 "weak assertions" tests in `src/frontend/core/parser/pratt/tests/nud.rs`
were retired, and 7 were kept** (a single directory cluster = the pratt prefix-parsing module;
criterion = all three gates in Part Seven of coding-rules **fail**: no clause gate, no
incident-history gate, and the body contains only weak assertions such as `is_some()` /
`is_none()`—it does not pin binding power or the parse result).

The difference from the first batch must be stated clearly: these tests **do contain assertions**
and are not empty tests. The reason for retirement is "all three gates fail + zero incremental
criterion coverage", not "no assertions"; every entry selected for removal identifies a **unit-level
replacement coverage test name in the same module**.

- **11 retired**: `test_prefix_info_int_literal`, `test_prefix_info_float_literal`,
  `test_prefix_info_string_literal`, `test_prefix_info_bool_literal`, `test_prefix_info_lparen`,
  `test_prefix_info_lbracket`, `test_prefix_info_if`, `test_prefix_info_while`,
  `test_prefix_info_for`, `test_prefix_info_ref`, `test_prefix_info_return`. The replacement
  coverage for every entry follows the **same** `parse_expression → parse_prefix → prefix_info` path
  and makes stronger assertions (pinning the AST shape rather than merely checking `is_some`):
  `test_parse_int_literal` / `test_parse_float_literal` / `test_parse_string_literal` /
  `test_parse_bool_true` / `test_parse_if_expr` / `test_parse_while_expr` / `test_parse_for_expr` /
  `test_parse_return_expr` in the same file, plus `test_grouped_expr` / `test_tuple` /
  `test_list_literal` / `test_list_empty` / `test_ref_expr` in
  `src/frontend/core/parser/tests/expressions.rs`.
- **7 kept**: `test_prefix_info_match`, `test_prefix_info_unsafe`, `test_prefix_info_spawn`,
  `test_prefix_info_at`, `test_prefix_info_break_removed`, `test_prefix_info_continue_removed`,
  `test_prefix_info_eof`—see the commit message for the per-entry rationale (task 0.6, second
  test-retirement batch). There are two categories of reason for keeping them: **the proof gate
  holds** (the first three, together with `test_prefix_info_at` / `test_prefix_info_eof`, are the
  corresponding facts' **only walkthrough points at the unit level**, and no second unit test in the
  repository observes them), and **the incident-history gate holds** (`break_removed` /
  `continue_removed` name #314).
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Generator correction (0.6-13)

**`body_span` truncated function bodies when it encountered braces inside literals—this has been
fixed.**

The old implementation balanced braces to find the function body without distinguishing real code
from braces in string/char literals or comments. Writing code such as `tokenize("{")` is common in
Rust, so the balance was thrown off and the function body was truncated: the body of
`test_prefix_info_lbrace` was previously truncated to the end of the file, and the "assertion
summary" captured the remainder of the file (`matchesx11 assertx24 …`), causing it to be classified
as "pending determination" rather than "retirement candidate"—**a misclassification**.

Fix: the new `mask_noncode` first replaces the contents of string literals, char literals, line
comments, block comments (which may be nested), and raw strings (`r"…"` / `r#"…"#` / `br"…"` /
`cr#"…"#`) with spaces (newlines are preserved, so line numbers and line counts do not change), then
balances the braces. **The mask is used only to locate function-body boundaries**; assertion
statistics and the incident-history gate still read the original text, and the criteria themselves
have not been relaxed. `--selftest` now includes 4 cases (paired and unpaired braces in ordinary
strings, braces in raw strings and block comments, and braces in char literals), each followed by a
sentinel test—the old implementation found the wrong boundary in all 4 cases, while the new
implementation finds all of them correctly.

### Tests affected by the same bug: 11 entries

Counting method: compare the **function-body boundaries before and after the fix** file by file and
test by test (the old implementation balanced braces in literals, while the new implementation
balances them after masking). Any entry whose boundaries differ is affected. Of 3,413 tests across
the repository, the old implementation found the wrong boundaries for **11**:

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

### Bucket differences before and after the fix: 2 entries

For the other 9 entries, **8 affected only the "assertion summary" column** (their buckets did not
change), while **1 did not even change its summary**
(`test_fstring_close_brace_escape_preserved_raw`: the old implementation omitted the closing `}`
line, which contained no assertion token). The 8 summary changes are listed individually in the
commit message.

| Test name                   | File                                          | Old bucket                                    | New bucket                                       | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| --------------------------- | --------------------------------------------- | --------------------------------------------- | ------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_prefix_info_lbrace`   | `src/frontend/core/parser/pratt/tests/nud.rs` | Pending determination / Pending determination | Pending determination / **Retirement candidate** | The real function body contains only the weak assertion `assert!(state.prefix_info().is_some())`; the file header and function body contain neither a `§` section number nor issue/regression/defect/incident ⇒ neither the clause gate nor the incident-history gate holds, and the body contains only a weak assertion such as `is_some()` ⇒ retirement candidate (a candidate is not a verdict; the proof gate still requires human review)                                 |
| `test_fstring_escape_brace` | `src/frontend/core/lexer/tests/literals.rs`   | Incident history / Keep                       | Clause / **Pending verification**                | The old implementation truncated the body to the end of the file and swallowed text containing "回归 / 缺陷 / 事故", incorrectly triggering the incident-history gate; the real function body contains no such wording ⇒ the incident-history gate no longer holds; the file header contains a verifiable provision (`§1.6.1` / `§1.6.2` / `§1.6.3` / `§1.6.4` / RFC-012) ⇒ the clause gate is hit, but it has not been confirmed by the sampling audit ⇒ pending verification |

The distribution changes accordingly: clause 1,713 → 1,714 · incident history 314 → 313 · keep 776 →
775 · pending verification 2,121 → 2,122 · pending determination 412 → 411 · retirement candidate
104 → 105. **The repository-wide `#[test]` count does not change (3,413)**—this round changes only
the implementation of the criteria, not any test.

## Third retirement batch (executed 2026-11-07)

**Batch 3: Of 5 retirement candidates under `src/middle/passes/codegen/tests/`, 2 were retired and 3
were kept after individual review.** (A single directory cluster = the tested module
`middle::passes::codegen`; criterion = all three gates in Part Seven of coding-rules **fail**.)

This batch continues the **keep policy** established by the previous batch: a unit-level observation
point can only be replaced by another **unit test**; corpus and integration tests are at the
process-boundary layer and cannot replace a unit observation point.

- **2 retired**:
  - `test_execute_module_with_global_slot` (`global_slot.rs`)—the function body is **word-for-word
    identical** to `test_global_slot_store_then_load_roundtrip` in the same file (after comments are
    removed, only the function name differs): both are `run_fixture()` +
    `assert_slot_is_42(&interp)`. Its doc comment claims to verify that the "`execute_module` entry
    path returns non-Void", but the body never observes the return value from `execute_module`
    (`run_fixture` discards it with `.expect(...)`)— the claimed intent is not implemented, and the
    function body is a pure duplicate ⇒ zero incremental criterion coverage. Replacement coverage =
    `test_global_slot_store_then_load_roundtrip`.
  - `test_scope_manager_basic` (`flow.rs`)—`test_scope_nesting` in the same file covers it strictly:
    positive lookup (`lookup("a").is_some()`), negative lookup (`lookup("b").is_none()`), the
    `scope_level` count, and the shape of the inserted `Symbol`
    (`symbol("a", Int(64), Local(0), false, 0)` has the same shape as the inline `Symbol` in this
    entry). "A name that was never inserted cannot be found" and "it cannot be found after being
    popped" follow the same path in `SymbolScopeManager::lookup` (walk the layers with
    `scope.get(name)` and return `None` if not found) ⇒ this entry adds zero incremental coverage.
    Replacement coverage = `test_scope_nesting`.
- **3 kept**:
  - `test_global_slot_store_then_load_roundtrip`—the **only observation point** for the path that
    "executes directly without serialization" (the serialized variant is a different path), and
    `assert_slot_is_42` asserts a concrete value.
  - `test_global_slot_survives_serialization_roundtrip`—the only observation point for a
    serialization round trip (`write_to` → `read_from` → execution).
  - `test_register_overflow` (`operand.rs`)—the **only** unit observation point for the `id > 255`
    rejection branch of `OperandResolver::to_reg` (the bytecode layer has separate overflow checks
    that do not cover this function; no second test in the repository pushes `to_reg` out of range).
    `is_err()` is a discriminating assertion (the test would fail if the guard were removed), not
    merely a check that nothing panicked.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

### One blind spot uncovered by this batch (**fixed in 0.6-15**, see "Generator criterion correction" below)

The census's "delegated assertion" recognition, `\b(assert|check)[A-Za-z_]*\s*\(`, **could not match
helper names containing digits**: `[A-Za-z_]*` excludes digits, so a call such as
`assert_slot_is_42(&interp)` was not recognized as an assertion— 2 of the 5 candidates in this batch
were consequently misclassified as "not a single assertion in the body".

After reviewing all 15 repository-wide "neither passes" entries individually (by allowing digits in
helper names and additionally recognizing the `match` + `panic!` form), **4 did in fact contain
assertions**: 3 used the numeric helpers above, and 1 was `test_weak_from_arc` in
`src/backends/interpreter/tests/weak.rs` (the `match` + `panic!` form; test-specification rule 6.1
requires `assert!(matches!(...))`, but the test does assert). The other 11 genuinely contained no
assertions.

**Taking these 4 directly from the machine's "neither passes" category would have wrongly deleted
tests with criteria**—individual human review in this batch prevented that; the generator-side fix
is described under "Generator criterion correction (0.6-15)" below.

## Generator criterion correction (0.6-15)

**Two criterion blind spots have been fixed: helper names containing digits, and the `match` +
`panic!` form.** This round **retires no tests** (the repository-wide `#[test]` count remains
3,411); it changes only how the generator recognizes whether a body contains assertions.

### What was fixed

1. **Digits are now allowed in the name portion of delegated assertions**:
   `\b(assert|check)[A-Za-z_]*\s*\(` → `\b(assert|check)[A-Za-z0-9_]*\s*\(`. The old pattern could
   not match helper names such as `assert_slot_is_42(&interp)`, so tests containing such calls were
   treated as having "not a single assertion in the body".
2. **Added recognition of the `match` + `panic!` form**: `match <expr> { … panic!(…) … }`—the
   assertion is written in one of the arms, and no `assert!` macro is visible lexically
   (test-specification rule 6.1 requires `assert!(matches!(...))`, but existing code contains this
   form). Detection method: scan the expression from the `match` keyword to the first `{`, determine
   the block boundary by **balancing braces**, and require a `panic!(` within the block. **The
   decision is made on masked lines**— braces in strings and comments do not participate in
   balancing, and a `panic!` in a comment is not treated as an assertion.

### Bucket differences: 3 entries (gate and disposition changed)

| Test name                                           | File                                           | Old bucket                            | New bucket                                    | Rationale                                                                                                                                                                                                                                                          |
| --------------------------------------------------- | ---------------------------------------------- | ------------------------------------- | --------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `test_weak_from_arc`                                | src/backends/interpreter/tests/weak.rs         | Neither passes / Retirement candidate | Pending determination / Pending determination | The body contains `match weak { RuntimeValue::Weak(_) => {} _ => panic!("Expected Weak variant") }`—it asserts the variant, but the form was not previously recognized; it is now recognized as an assertion, and the machine does not judge its coverage strength |
| `test_global_slot_store_then_load_roundtrip`        | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending determination / Pending determination | The assertion is delegated to `assert_slot_is_42(&interp)`—the helper name contains a digit, so the old pattern could not match it; it is now recognized as an assertion                                                                                           |
| `test_global_slot_survives_serialization_roundtrip` | src/middle/passes/codegen/tests/global_slot.rs | Neither passes / Retirement candidate | Pending determination / Pending determination | Same as above (the serialization round-trip entry)                                                                                                                                                                                                                 |

Another **77 entries changed only the "assertion summary" column** (their gates and dispositions did
not change): most gained `match_panicxN` in the summary (the body contains a `match` + `panic!`
form), and 4 gained `helperxN` (3 in `src/driver/tests/manifest_error.rs` and 1 in
`src/package/tests/cache.rs`—helper names containing digits).

**The relaxation changes only the "neither passes" tier**: this tier is the machine's **certain
verdict** (not a single assertion in the body), and its criterion is a hard requirement; "retirement
candidate" is only a pool awaiting human review, and the size of that pool is not a verdict.
Therefore, all other buckets, including the weak-assertion pool, continue to use the original
criteria. Result: gates—neither passes 14 → 11 · pending determination 923 → 926;
dispositions—retirement candidate 103 → 100 · pending determination 411 → 414.

### Review of the 11 remaining "neither passes" entries

After individually reading the source for all 11 repository-wide "neither passes" entries, **all 11
genuinely contain no assertions** (including no `assert*` / `check*` helpers, no `match` + `panic!`
form, and no `#[should_panic]`):

| Test name                                       | File                                             | What the body actually does                                                                     | Review conclusion                                            |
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
| `test_cli_modules_available_on_native`          | src/tests/feature_gate.rs                        | Constructs lsp / repl and discards them (inside the wasm32 cfg gate)                            | Genuinely no assertions                                      |
| `test_z3_modules_available_on_native`           | src/tests/feature_gate.rs                        | Constructs a `Z3Backend`; `let _: Z3_context = std::ptr::null_mut();` is only a type annotation | Genuinely no assertions                                      |

Of these, 5 (`test_normalizer_context` and the 4 entries in reducer.rs) were classified as "Keep"
because the 0.6-11a decision table **could not identify replacement coverage**; this round's review
reached the same conclusion.

### Reverse spot check: did the relaxation go too far?

From the 88 entries "newly recognized as assertions", 5 were selected with the fixed seed
(20261107), and their source was read to confirm that they genuinely assert:

| Spot-check entry                                            | File                                                 | Assertion in the source                                                                                                                                    |
| ----------------------------------------------------------- | ---------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `test_substitute_through_assoc_type`                        | src/frontend/core/types/tests/substitute.rs          | Two `assert_eq!` calls in the matching arm of the `match`; otherwise `panic!("Expected AssocType")`                                                        |
| `test_unlisted_file_rejected`                               | src/package/tests/yxpkg.rs                           | The matching arm contains `assert!(msg.contains("src/evil.yx"))`; the unmatched arm contains `panic!("expected InvalidPackage, got …")`                    |
| `test_assignment_constraint_dynamic`                        | src/frontend/core/sema/inference/tests/assignment.rs | The matching arm contains `assert_eq!` comparing the constraint type; the unmatched arm contains `panic!("不是 Dynamic 变体…")`                            |
| `test_delta_add_token`                                      | src/lsp/handlers/tests/semantic_tokens.rs            | The matching arm contains `assert!(!delta.edits.is_empty())`; the unmatched arm contains `panic!("Expected TokensDelta variant")`                          |
| `test_e2e_phase4_into_diagnostic_predicate_violation_e4018` | src/frontend/core/sema/tests/rfc027_phase4_e2e.rs    | The matching arm contains three `assert_eq!` / `assert!` calls checking the error code and message; the unmatched arm contains `panic!("不是 Disproved…")` |

All 5 assert concrete values or concrete variants (replacing the implementation with another correct
path would make them fail)—**the relaxation did not go too far**. The reverse controls were also
added to `--selftest`: a `match` without `panic!`, and a `panic!` that appears only in a comment;
neither may be recognized as an assertion.

### The criterion has teeth (developmental proof)

When the generator is rolled back to the old implementation (`HELPER_RE` without digits and with
`match` + `panic!` recognition disabled), the newly added `--selftest` cases are **all red**, with
exit code 1; the new implementation passes all of them.

### Rollback

The generator and census table are in the same commit, and `git revert <sha>` restores the whole
thing.

## Fourth retirement batch (executed 2026-11-07)

**Batch 4: Of 10 "retirement candidates" in the directory cluster `src/backends/interpreter/` (the
interpreter backend's test directories), 1 was retired and 9 were kept** (a single directory
cluster; all three files were read before deciding: 4 in `tests/bytecode_load.rs` · 2 in
`tests/weak.rs` · 4 in `executor/tests/debug.rs`). Criterion = the **three gates** in Part Seven of
coding-rules; keep policy = "a unit-level observation point can only be replaced by another unit
test; corpus/integration tests are at the process-boundary layer"; **a decision to delete must
identify a concrete replacement coverage test name; if it cannot be identified or understood, the
entry is kept**.

- **1 retired**: `test_capture_stack_includes_current_frame_during_step`
  (`src/backends/interpreter/executor/tests/debug.rs`)—`test_capture_stack_during_execution` in the
  same file follows the same path (`make_module` + `load_module_for_stepping`, followed by one step
  and then `capture_stack`), and its assertions are **strictly stronger**: it asserts that the stack
  is non-empty and that `stack[0].function_name == "main"` (pinning the top-of-stack position),
  whereas the listed entry asserts only `stack.iter().any(|f| f.function_name == "main")` (any
  position is sufficient) —the former being true implies the latter ⇒ zero incremental criterion
  coverage.
- **9 kept**: `test_run_bytecode_file_roundtrip` · `test_run_bytecode_file_invalid_magic` ·
  `test_run_bytecode_file_version_mismatch` ·
  `test_run_file_with_yxbc_magic_uses_bytecode_load_path` · `test_weak_upgrade_some` ·
  `test_weak_upgrade_none` · `test_step_on_empty_stack_returns_ok` ·
  `test_step_out_returns_to_caller` · `test_run_to_completion`—after reading each source
  individually, each is the **only unit observation point** for a property (the distinct
  magic-number/version branches for loading, the YXBC routing layer, the Some/None sides of Weak,
  stepping on an empty stack, the step_out stack pop, and running to completion with an empty
  stack), and no unit test capable of replacing them could be identified ⇒ the hard requirement is
  to keep them. See the commit message for the per-entry rationale (the decision table is not
  included in this page).
- **Figures**: repository-wide `#[test]` 3,409 → 3,408; 1 decision to delete = `git diff` counts one
  `-#[test]` line and zero `+#[test]` lines; the dominating test
  `test_capture_stack_during_execution` passes when run on its own. Census: retirement candidate 99
  → 98 · pending determination 925 → 924 · clause 1,713 · incident history 313 · proof 447 · neither
  passes 11 · pending verification 2,121 · keep 775.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Fifth retirement batch (executed 2026-11-07)

**Batch 5: 1,353 unit tests were retired in bulk under the mechanical rule "for the same symbol and
result category, keep only the strongest entry"** (only unit tests under `src/**/tests/**` were
changed; not a single entry on the E2E surfaces `tests/yaoxiang/**`, `tests/integration/**`,
`tests/formatter_integration.rs`, `tests/yx_runner*.rs`, or `tests/project-corpus/**` was touched).

- **Rule (mechanically executed, without individual justification)**: for the same tested symbol +
  the same assertion result category, keep only the entry with the strongest assertion and remove
  the rest.
  - Tested symbol = a repository symbol called in the test body (including one level of propagation
    through a helper in the same file); when multiple symbols are reached, classify by the **primary
    symbol** (the first repository call). Symbols are qualified by repository path and are not
    merged across modules by bare name.
  - Result category = a concrete value / a specific error code (E code) / a specific variant match /
    only checking ok / only checking err / only should_panic.
  - Strength = `assert_eq!`/`assert_ne!` > `assert!`/`matches!` (or match + `panic!`) >
    `is_ok`/`is_some`/`is_err` > `should_panic` > none; when entries are equally strong, keep the
    first one to appear in the file.
  - When one test asserts multiple categories (making the primary category indeterminate), **keep
    it** and do not guess.
- **Three exceptions (not one entry was removed)**: ① the name or comment names `issue #`
  / 回归 / 缺陷 / 事故 (the incident-history gate); ② a symbol has only one test (removing it would
  leave the symbol without a unit observation point); ③ `#[should_panic]` and this is the symbol's
  only should_panic case. **Zero of the 313 incident-history-gate entries or 11 "neither passes"
  entries were retired.**
- **Figures**: repository-wide `#[test]` 3,408 → 2,055; 1,353 decisions to delete = `git diff`
  counts 1,353 `-#[test]` lines and zero `+#[test]` lines. Census (by gate, using the current values
  after the 0.6-19 sampling-audit deprecation): clause 808 · incident history 313 · proof 424 ·
  pending determination 499 · neither passes 11. Census (by disposition, current values): keep 737 ·
  pending verification 1,054 · pending determination 203 · retirement candidate 61. This batch's
  retirement volume by gate: clause 902 · pending determination 428 · proof 23 (0.6-19 reclassified
  9 entries previously classified as "the audit confirmed genuine support" as pending verification,
  so the current gate/disposition values differ from those at the close of the fifth batch).
- **Cleanup accompanying the removals**: helper functions used only by removed tests, imports that
  became invalid, and structure fields that became unused were removed as well
  (`cargo clippy --all --all-features --all-targets -- -D warnings` reported 0 warnings).
- **Two out-of-bounds removals that must be recorded**: the census originally classified 29 entries
  as "Keep", but this batch's rule still removed them—23 status anchors (names containing
  unchanged/anchor/guard/preserve/baseline, many of which are **domain-term** false positives such
  as "guard" or "preserves", for example `test_while_guard_scope_balanced`) and 6 clauses whose
  genuine support had been confirmed by the audit. This batch followed the closed list of three
  exceptions on the criterion card and did not add protection for these two categories; to restore
  them, fill them back in using the keep/delete comparison table on this page.
- **Failure and deprecation of the sampling audit**: the 40-entry sample was drawn from the test
  pool with a fixed seed; after the fifth batch's retirement, 38 entries from the original sample no
  longer existed, so the audit's `--check` always reported "missing 38 entries, 38 extra entries".
  This sampling audit was deprecated and removed in 0.6-19 (the script, data file, and generator
  dependency were all removed); see "Sampling audit deprecation" below.
- **Rollback**: the entire batch is one commit (this page and `test-gate-census.tsv` are in the same
  commit), and `git revert <sha>` rolls it back as a whole.

## Sixth retirement batch (executed 2026-11-26)

**Batch 6: The mechanism rollback from the 4.9.9 narrowing round retired 28 tests whose mechanism
had been removed; 4 additional prohibition criteria had never landed.** This batch does not decide
whether tests should be kept through the three gates. Instead, the mechanism under test was **rolled
back as a whole**: the criteria written during the first six rounds before 4.9.9 for downstream
ambiguity mechanisms (candidate-provider priority / candidate-signature comparison /
owner-compatibility reasoning / IR-side named-argument fallback / the import-name resolution-point
E5006 prohibition) were retired along with the mechanisms; the mechanisms no longer exist, so the
tests have no subject. These deletions are registered as a "batch" under coding-rules 7.3 and do not
enter the retirement-candidate pool.

- **What was removed**:
  - `src/driver/tests/named_args_cross_unit_method.rs`: 30 → 2 entries (28 removed: 27
    downstream-mechanism criteria from the first six rounds
    - 1 alias-import named-argument criterion). The 2 retained entries pin the minimal fix for
      bare-name imports.
  - `src/driver/tests/type_import_ambiguity.rs`: all 4 E5006 prohibition criteria were retired—the
    file existed only in an intermediate 4.9.9 commit, and neither the parent commit nor the landed
    table for that version included it; after the prohibition was withdrawn, there was no subject
    under test, so this batch does not decrement the landed table.
  - The `tests/yaoxiang-multifile/named-args-cross-unit-method-alias-overload/` project fixture was
    retired (the alias-import candidate-injection surface was rolled back, and the fixture behavior
    no longer holds); the same-name corpus differential-baseline entry was removed in the same
    batch. The baseline criteria are stated separately: **relative to the direct parent commit
    `ac810e97`, 405 → 404 rows** (the intermediate state contained the fixture); **relative to the
    pre-4.9.9 baseline `08ccacc5`, 403 → 404 rows** (+1 base fixture `named-args-cross-unit-method`;
    the retired `alias-overload` never entered the final history).
- **Which gate applies**: the 2 retained entries = **the incident-history gate** (they pin a real
  defect registered in 4.9.9: a cross-unit named argument could not obtain the declaration-time
  parameter name, and `E1014 available` was empty); among the 28 retired entries, most of the
  downstream-mechanism criteria originally added in the first six rounds were under the
  incident-history gate, but the reason for deletion in this batch is **not** the three gates (they
  were not judged unworthy of retention); rather, the mechanism under test was rolled back.
- **Replacement coverage**: cross-unit named arguments through a bare-name import = the 2 retained
  driver-level criteria + the project fixture `named-args-cross-unit-method`; the ambiguity surface
  no longer has rejection logic (the requirement was rolled back), so there is no replacement
  criterion; the 4.9.8 dispatch-attribution criteria (10 driver entries + 5 integration entries)
  remain unchanged.
- **Restoration**: `test_method_param_info_empty_name_table_returns_none` in
  `src/middle/lower/tests/query.rs` was restored in the same batch (the `method_param_info`
  empty-name-table guard is retained; this form is unreachable in the public syntax and is a
  defensive guard whose unit test prevents accidental removal).
- **Figures** (after this batch was regenerated): repository-wide `#[test]` 2,680 entries / 334
  files; the previous landed table had 2,688 entries → the current tree has 2,680 (−8); the current
  tree has 1 entry absent from the old table, and the old table has 9 entries absent from the
  current tree; 0 same-key rows had their contents recomputed.
- **Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the code are
  in the same commit), and `git revert <sha>` rolls it back as a whole.

## Sampling audit deprecation (0.6-19)

**Criterion**: the sampling audit (0.6-10) measured the "actual support rate of clause citations",
but after 0.6-18 the retention rule no longer inspects citations (it changed to "for the same symbol
and result category, keep only the strongest entry", and the test pool shrank from 3,408 to 2,055).
Of the original 40-entry sample, 38 no longer existed, so the audit's `--check` always reported
"missing 38 entries, 38 extra entries"—keeping it would only produce a continuous alarm. It was
therefore **deprecated and removed**.

**What was removed**: the sampling-audit script under `scripts/dev/` (the one that reproduced the
40-entry sample with a fixed seed) and its JSON data file (40 per-entry decisions and rationales).

**The generator's dependency was removed at the same time**: the generator previously read that JSON
and classified "the audit confirmed genuine support" as "clause gate + Keep"; that branch has been
removed—**clause citations no longer have an "audit-confirmed" tier** and always fall under "clause
/ pending verification".

**Distribution changes** (not one of the repository-wide 2,055 `#[test]` entries was changed, and
the TSV was regenerated): keep 746 → 737 (−9: the 9 entries previously classified as "the audit
confirmed genuine support" fell back to pending verification); pending verification 1,045 → 1,054;
by gate: clause 811 → 808, pending determination 496 → 499 (all others unchanged: incident history
313 · proof 424 · neither passes 11).

**Rollback**: the entire batch is one commit (this page, `test-gate-census.tsv`, and the generator
are in the same commit), and `git revert <sha>` rolls it back as a whole.

## Rerunning and self-checking

```bash
python scripts/dev/test-gate-census.py            # Recompute and overwrite the TSV (both runs are byte-for-byte identical)
python scripts/dev/test-gate-census.py --check    # CI/pre-commit: check whether the TSV matches the current tree
python scripts/dev/test-gate-census.py --selftest # Minimal positive/negative self-tests (does not scan the repository)
```

The generator performs lexical classification only, and its boundaries are stated truthfully:

- **Delegated assertions are recognized only by name** (`assert*`/`check*` helper functions). If a
  test's assertion is hidden in a helper whose name lacks these prefixes, it is misclassified as "no
  assertions"—the first batch of 26 entries (21 retired / 5 kept) and the second batch of 18 entries
  (11 retired / 7 kept) were each manually reviewed at the function-body level.
- **Function-body boundaries (fixed in 0.6-13)**: when the generator finds a function body, it
  balances braces, and braces in string/char literals or comments throw off the balance, truncating
  the function body—`test_prefix_info_lbrace` (whose body contains `tokenize("{")`) was previously
  truncated to the end of the file, and the "assertion summary" captured the remainder of the file,
  classifying it as "pending determination" rather than "retirement candidate". It now masks
  non-code regions first (strings / char literals / line comments / block comments / raw strings)
  and then balances the braces; see "Generator correction" below.
- **Delegated-assertion recognition (fixed in 0.6-15)**: the old pattern
  `\b(assert|check)[A-Za-z_]*\s*\(` did not allow digits in `[A-Za-z_]*`, so a call such as
  `assert_slot_is_42(&interp)` was not recognized as an assertion—a test containing such a call
  would be misclassified as having "not a single assertion in the body". At the time, 4 of the
  repository's 15 "neither passes" entries were measured as actually containing assertions (3
  numeric helpers + 1 `match` + `panic!` form). The name portion has now been relaxed to
  `[A-Za-z0-9_]*`, and `match` + `panic!` form recognition has been added; see "Generator criterion
  correction" below.
- **The proof gate is not decided by the machine**: any test that misses both gates falls only under
  "pending determination" or "retirement candidate"; the generator does not declare that it "should
  be deleted".
- **No deduplication across files**: exactly duplicated tests are not identified in this table
  (0.6-2 measured them at only 1%, so they do not constitute a retirement surface).
- **Clause citations are always pending verification**: a verifiable section number in the file
  header only shows that the test "maps to a clause that can be named explicitly"; it does not mean
  that the citation supports the assertion. The machine does not decide whether it does, so even a
  clause hit advances only to "pending verification" and must be verified by a human before the test
  can be kept.

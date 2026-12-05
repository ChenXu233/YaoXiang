# Coding Rules

> **This document is the sole authoritative source for YaoXiang code-change rules.** It describes
> the rules precisely and contains no diagnosis of the current state or historical justification.
> Entry point: [HOWTO.md](HOWTO.md) (pre-work self-check) → this document (rules) → PR template
> (mandatory when submitting).

## Part One: Three Prohibitions

### Prohibition One: No Inventing New Concepts

Before adding any `pub` type / enum / constant table / concept, all four of the following criteria
must pass. Any match constitutes a violation:

| Criterion                                   | Rule                                                                                                                                                             |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Overlapping responsibility               | The new item shares at least half of an existing item's variant names and their responsibilities overlap → violation                                             |
| B. Insufficient call sites                  | The new `pub` item has < 2 call sites (only the definition and one call site) → violation; it cannot be shown to be a concept rather than a local implementation |
| C. Disambiguating alias required            | An alias of the form `use … as XxxBinOp` is needed to distinguish semantically equivalent items → violation                                                      |
| D. Differences bridged with a synonym table | Differences are bridged through hand-written string matching → violation; exhaustive matching or explicit conversion must be used instead                        |

### Prohibition Two: No Accumulating Responsibilities

A module is responsible for only one category of responsibility. There are no line-count, size, or
file-size gates—size problems are solved by separating responsibilities, not by numbers.

| Criterion                             | Rule                                                                                                                                                                                                                                                                                         |
| ------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| A. Responsibility category            | The new code does not belong to any **existing responsibility category** of the target module (it would be a second or subsequent category) → violation; create a new module or move the existing code for that responsibility as well. **Requires human judgment and cannot be mechanized** |
| B. Bypassing the authoritative source | A new table entry is added without updating the sole authoritative source (a hand-written duplicate that bypasses the authoritative table) → violation                                                                                                                                       |
| C. Boundary erosion                   | Any new cross-layer dependency (L2→L3, L4→L1/L2), `include!`, or cross-layer `pub(crate)` leakage is added → violation. **Can be mechanized and checked by CI**                                                                                                                              |

### Prohibition Three: Refactor, Do Not Patch

| Criterion                 | Rule                                                                                                                                                                           |
| ------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| A. Synonymous duplication | The same behavior appears in ≥ 2 places (aliases / conversions / stage wiring / error mapping) → violation; it must be lifted into a shared layer                              |
| B. Excessive fan-out      | A single modification must synchronously update ≥ 3 existing synonymous mappings → **classified as an architectural change**; stop work and follow the design-document process |
| C. New entry point        | Adding an “Nth entry / table item” instead of registering it in the declarative stage table → violation                                                                        |

## Part Two: Decision Procedure (D0–D4)

Every code change must pass five gates in order. Each gate is a decidable Boolean condition, and
**stop at the first match**:

```
D0  门禁本次改动是否触碰任何一张已存在的表（错误码/opcode/类型/入口阶段）？
             ├─ 是 → 能指出该表的唯一权威实现模块吗？
             │        ├─ 能 → 继续
             │        └─ 不能 → ⛔ 停止。先建立权威源
             └─ 否 → 继续
                    ↓
D1  防生造去掉新概念后，能否用「既有概念 + 参数」表达同样的语义？
             ├─ 能 → ⛔ 禁止新增。理由记入 PR
             └─ 不能 → 继续
                    ↓
D2  防并行新概念是否与某既有概念同语义（变体名重合 ≥ 半数）？
             ├─ 是 → 有 From/TryFrom 转换且机检吗？
             │        ├─ 有 → 继续
             │        └─ 无 → ⛔ 合并为一份（禁止用 import 别名区分）
             └─ 否 → 继续
                    ↓
D3  补丁?    依次判定，命中即止：
             1) 同一行为需在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层
             2) 需要新增"第 6 个入口"？         → 是 → ⛔ 禁止手工接线，改为登记进阶段表
             3) 一次修改要改 ≥3 处同义映射？   → 是 → ⛔ 判定为架构变更，停工走设计文档
             4) 以上皆否                       → 允许局部补丁，但必须附带回归测试
                    ↓
D4  职责?    本次新增代码属于目标模块已有的职责类别吗？
             ├─ 否（第 2 类及以上）→ ⛔ 新建模块，或把该职责的现有代码一并搬过去
             └─ 是 → 合规
```

**Trade-off criteria (throughout D0–D4)**: A solution may be rejected **only** on grounds of
**correctness** and **readability**; “the size of the change,” “whether it introduces a new
mechanism,” and “implementation cost” **do not constitute grounds for rejection**. This is
consistent with Prohibition One: Prohibition One constrains “whether concepts are duplicated,”
whereas this rule constrains “whether the grounds for choosing a solution are valid.” A solution
rejected on the grounds of change size or a new mechanism is rejected outright during review.

Trade-offs requiring a user decision (architecture choices, semantic discrepancies,
registration/non-registration, breaking changes, priority insertion) must provide all four items
required by “When to Request a User Decision (Mandatory)” in the repository root's `AGENTS.md`:
situation and evidence; item-by-item pros and cons; an explicit recommendation and its cost; and
breaking changes called out by name.

**Semantic correction routing (07's routing criteria)**: D0–D4 all remain in force, with one
additional “error type” classification—**classes A/B/C** (the old behavior was **unsuccessful**:
crash/stack overflow, silent failure, silent mismatch, silent no-op, or silently giving the wrong
answer) **may be fixed as part of the refactoring**, provided that **it fails before the fix and
passes afterward + the externally observable behavior of programs that previously succeeded does not
change + it is registered in the same commit + the baseline is regenerated in the same commit and
manually reviewed**; **classes D/E/F** (changing the externally observable behavior of a previously
successful program, an external contract table, or making an RFC-level design change) **must first
receive a user decision**. The expanded criteria are described in
[07 § Semantic Correction Routing Criteria](architecture/07-equivalence-oracle.md); the required PR
block gains a line for “Error type (A–F).”

## Part Three: Red Lines (Reject During Review)

1. **Do not modify code you have not reviewed**—if you have not opened the file being changed or
   grepped the relevant references, you may not modify it
2. **Do not defer core functionality to a future implementation**—do not add `todo!()`,
   `unimplemented!()`, a silent-discard pattern such as `Vec::new() // Not implemented yet`, or an
   indefinite “separate issue.” If one is found, fix it or register it as a task in the current
   phase
3. **Do not delete tests or relax criteria to get a green build**—if that is not possible, the
   implementation is defective; report it truthfully and reassess. That is not a reason to change
   the criteria. **Test admission and retirement follow Part Seven**: a test may be retired only if
   it fails all three gates (clause / history / proof); “delete it because it is red” is always
   rejected
4. **Do not use import aliases to reconcile semantically equivalent concepts**
5. **Do not add `include!` or reverse cross-layer dependencies; cross-layer `pub(crate)` leakage may
   only decrease, never increase**
6. **The required PR block must be completed truthfully**—if you cannot name the D0 authoritative
   source module, you did not investigate, and the PR is rejected outright; if “Error type (A–F,
   according to 07's routing criteria)” is omitted or does not match the actual change, it is
   likewise rejected outright

## Part Four: Division of Labor Between Machines and Humans

**Mechanical issues go to tools; review should focus only on non-mechanical issues.**

| Category                                                                                                                          | Actor                                                                      |
| --------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------- |
| Formatting, linting, table consistency, boundary erosion (Prohibition Two C), test wiring, and cross-layer dependencies           | Tools: `cargo fmt` / `clippy` / `build.rs` gates / `scripts/ci/check-*.py` |
| Responsibility-category determination (Prohibition Two A), D3's “patch or architectural change” decision, and exemption rationale | Humans: required PR block + review                                         |

**Corrections are written directly into the text, with no old-versus-new comparison**: When
documentation or comments conflict with the facts, rewrite the text to match the facts and delete
the old wording; do not retain the old text and append a “revision note” or “formerly… now…”
comparison—readers should not encounter the wrong text before the correct text. The **process
evidence** (red→green, before/after diff, decision number) belongs in the commit message, not in the
body being corrected. Work orders and change lists (such as the change list in `02`) are exempt from
this restriction.

## Part Five: Exemption Mechanism

- Exemptions from machine-enforced criteria must always use an inline `// reason: <理由>` comment
- The number of exemptions is itself included in the gate report, and each exemption is reviewed
  individually
- An exemption is an **exception credential**, not a **routine practice**; when a second exemption
  of the same kind appears, the correct action is to change the rule or criterion, not to add a
  third exemption

## Part Six: Code Review Checklist

Every PR review goes through each of the following:

- [ ] **D0** Does the change touch any table? Which module is that table's sole authoritative
      implementation?
- [ ] **D1** Can the new concept be expressed using an existing concept + parameters? If not, where
      is the rationale recorded?
- [ ] **D2** Is it semantically equivalent to an existing concept? Where is the conversion? Is an
      import alias required?
- [ ] **D3** Does the same behavior appear in ≥ 2 places? Is a new entry point being added instead
      of being registered in the stage table? Will ≥ 3 synonymous mappings need to be changed?
- [ ] **D4** Does the newly added code belong to an existing responsibility category of the target
      module?
- [ ] **Silent channel** For a “registration-consumption” mechanism (one side registers data while
      the other consumes it, such as SemanticDB, proof_calls, or an obligation ledger), are the
      producer-side and consumer-side **direct-drive** tests delivered in the same batch? If a
      consumer-side test manually constructs registered data while the producer side has no
      direct-drive evidence, the mechanism exists only on the surface and the data flow never
      actually occurs; reject it (three existing examples: proof_calls, declaration-driven
      comparison, and the LSP semantic index)
- [ ] **Boundary** Has the boundary been eroded? Are there new cross-layer dependencies, `include!`
      directives, or cross-layer `pub(crate)` leakage?
- [ ] **Check admission** Which of the three gates in Part Seven does the new test / gate pass?
      Where is the rationale recorded? (For checks that pass the **Proof** gate, also answer: would
      it turn red if replaced with another correct implementation?)
- [ ] **Division of labor** Are mechanical issues covered by tools? Is review spending time only on
      non-mechanical issues?

## Part Seven: Admission and Retirement of Checks and Tests

**A green result proves nothing.** A check has only negative epistemic value—it proves that “this
time, it did not get this point wrong.” Whether a check is worth keeping depends solely on whether
it guards a **property that has been explicitly written down**; if that cannot be answered, it is
not a safety mechanism, but a tax on people who follow the rules.

### 7.1 The Sole Validation: Replace It with Another Correct Implementation—Does It Turn Red?

| Result            | Meaning                                                                                                                | Disposition                                      |
| ----------------- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------ |
| Turns red         | It freezes an **implementation choice** (rendered text, message wording, exact line number, internal structural shape) | Characterize it; **do not admit it to the gate** |
| Does not turn red | It guards a **property**                                                                                               | Legitimate check                                 |

Any check that “freezes the current output wholesale” (a full snapshot, byte-for-byte comparison)
will necessarily turn red when replaced with another correct implementation—by definition, it cannot
pass this gate.

Corollary: the atomic unit of a test is not “one test,” but **a falsifiable distinction**. N tests
that exercise the same code path, use the same class of inputs, and assert the same intent add zero
incremental information; the number itself—“this repository has thousands of tests”—does not
constitute evidence.

### 7.2 Admission: Three Gates

A new check must pass at least one of the following **three gates**, and the rationale must be
recorded in a header comment in the test file or in the commit description:

| Gate        | What must be provided                                                                                                                      |
| ----------- | ------------------------------------------------------------------------------------------------------------------------------------------ |
| **Clause**  | The specific clause of the SPEC / RFC                                                                                                      |
| **History** | A real failure: which change, which defect, and how it was exposed                                                                         |
| **Proof**   | ① What the property is; ② why it **must** hold, independently of implementation choices; ③ why this test is its cheapest observation point |

The three gates are **not equivalent**: a clause is an external constraint and may be ambiguous;
history covers only the occurrence that actually happened; **proof covers the entire class of
properties** and therefore withstands time best—its value lies not in what it has caught, but in the
class of violations it blocks.

The third gate must have teeth. “This is an invariant” is easy to say, but most things described
that way actually freeze the current implementation. All three gates share one validation (7.1): if
a check turns red when replaced with another correct implementation, return it to
characterization—it is not proof, but a freeze disguised as proof.

### 7.3 Retirement: Reversed Burden of Proof

Evaluate existing checks against 7.2: keep those that pass any one gate; delete those that pass
none. There is no “observation period,” “downgrade to advisory,” or “mark as characterization and
keep”—all three merely prolong the life of something whose rationale cannot be articulated.

- **Deletion is not irreversible**: history remains in git and can be recovered from a commit when
  needed. Precisely because it can be recovered, “delete first and retrieve it if needed” is
  preferable to “keep everything unconditionally”;
- Delete in batches, with one commit per batch that can be reverted as a whole;
- Each batch records in the commit message “what was deleted, which gate it was judged against, and
  whether replacement coverage exists.”

### 7.4 Cost Discipline

Cost and legitimacy are unrelated. Cost must be measurable (using the repository's existing `cost:`
resource-profile marker) and included in the gate budget. **Do not use “CI runs in parallel, so it
does not matter” as a justification**—parallel execution saves wall-clock time, not each person's
local self-check time, and only the latter is paid every day.

### 7.5 Boundary with Red Line 3

Red Line 3 concerns **motivation** (changing a criterion so that CI turns green), whereas this
section concerns **cost-benefit** (whether the check is worth its cost); the two do not conflict.

**Order of adjudication in conflicts (mandatory)**: ① Is it red now because the **implementation is
wrong**, or because the **criterion is wrong**? ② If that cannot be answered, do not delete it and
do not change the criterion; ③ If the **criterion is wrong**, retire the check through 7.3; do not
change the assertion.

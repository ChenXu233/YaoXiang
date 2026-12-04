# Repository Maintenance Mechanism and Code Placement Decision Procedure

> **The rules themselves have been relocated (2026-10-05)**: The **exact rule descriptions** for the
> three prohibitions, D0–D4, the red lines, and the review checklist are in
> [coding-rules.md](../coding-rules.md)—the sole long-term source of truth. This document is
> retained as the **2026-10 diagnostic and decision record**: incident evidence, line references,
> external convention references, and arguments for rejected alternatives; it co-evolves with
> RFC-039. When applying the procedure, cite coding-rules.md, not this document, as the source of
> the rules.

> **Companion design document**. This document is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). It records the
> repository maintenance mechanism and decision criteria; it does not produce compiler code.

## Positioning and Scope

This document defines an **executable procedure for "where new code belongs, how it should be
written, and when work must stop for refactoring rather than patching"**. The three prohibitions
are:

1. **No reinvention**—before introducing a concept, prove that it does not duplicate an existing
   concept.
2. **No responsibility accumulation**—a module is responsible for only one category of
   responsibility; create a new module when adding another.
3. **Patching instead of refactoring**—every change must first pass through the decision procedure.

**This document covers**: the decision process for adding or modifying code, machine-checkable
rules, the code review checklist, and references to external conventions.

**This document does not cover**: the four-layer model and directory structure (see
`01-routing.md`), stage contracts (see `02`), or specific refactoring designs (see `03`–`07`).

## Current State: Why This Mechanism Is Needed

This repository has **mature countermeasures, but the same failure mode has occurred at least
once**. The following incidents have been confirmed:

| Incident                                                                                                                                                                                                                                           | Scale                                                                         | Violated prohibition                                    |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------- | ------------------------------------------------------- |
| 3 parallel type representations (`ast::Type` / `MonoType` / `ir::Type`) plus a serialized `type_table`, reconciled through a hand-written synonym table `"Int"                                                                                     | "int"                                                                         | "i64" => ...`                                           | `ir.rs:3` re-exports with `pub use`; synonym table at `mono.rs:618-643` | Reinvention + concealment through patching |
| 2 parallel operator enums (`ast::BinOp/UnOp` vs. `const_data::BinOp/UnOp`), **with no `From`/`TryFrom`**, distinguished through the import aliases `AstBinOp`/`CEBinOp`/`B`; the bytecode layer has a third set (`BinaryOp`/`UnaryOp`/`CompareOp`) | Aliases in 5+ files; hand-written lossy conversion at `const_eval.rs:185-216` | Reinvention                                             |
| 5 compiler entry points each manually wire their stages                                                                                                                                                                                            | Behavioral inconsistencies in 11 places                                       | Concealment through patching                            |
| 8 test subtrees were never compiled because their parent modules omitted `mod tests;`                                                                                                                                                              | 1005 lines / 78 tests never ran                                               | Responsibilities not separated (nowhere to place tests) |
| **`ir_gen.rs` has 8448 lines because it simultaneously handles 6 unrelated responsibility categories** (symbol table / module-level globals / statement lowering / constant folding / loop iteration / call dispatch)                              | —                                                                             | **Responsibility accumulation**                         |
| **`From<BytecodeFile>` has 1400 lines because the entire file structure was stuffed into a single `From`**                                                                                                                                         | —                                                                             | **Responsibility accumulation**                         |
| `include!` stitches together 1547 lines, and the file has no module identity (**resolved in P5 5.1**)                                                                                                                                              | The repository's sole `include!` has been eliminated                          | Responsibility accumulation                             |
| **Meanwhile**, `build.rs` imposes a build-time hard gate on error codes and calls `panic!` immediately on any inconsistency                                                                                                                        | 145 codes + `--fix` remediation                                               | — This is a positive example                            |

**Key observation**: Positive examples and incidents coexist in the same repository. The difference
is not capability, but whether there is a mechanism that turns "taste" into machine-checkable rules.
`build.rs:19-55` has already proved that this approach is feasible—**all this mechanism needs to do
is generalize it**.

## Target Design

### Operational Definitions of the Three Prohibitions

Each prohibition is backed by **measurable criteria**, not slogans.

#### Prohibition One: No Reinvention

Before adding any `pub` type / enum / constant table / concept, it is compliant only if all four
criteria pass:

| Criterion                                     | Content                                                                                                                                                                     | Repository incident on which it is based                                              |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- |
| **A. Responsibility-overlap detection**       | The new item's variant names overlap with an existing item by ≥ half, and their responsibilities overlap → violation                                                        | 3 sets of operator enums (ast / const_data / bytecode)                                |
| **B. Insufficient call sites**                | The new `pub` item has fewer than 2 call sites (only the definition and one call site) → violation. It cannot be shown to be a "concept" rather than a local implementation | —                                                                                     |
| **C. Disambiguating alias required**          | An alias such as `use … as AstBinOp` / `CEBinOp` / `B` is required to distinguish semantically equivalent items → violation                                                 | `const_eval.rs:19,1061`, `ownership.rs:19`, `termination.rs:15,226`, `ir_gen.rs:2317` |
| **D. Reconciliation through a synonym table** | The new or modified item relies on hand-written string matching to reconcile differences → violation; it must use exhaustive matching or explicit conversion instead        | `mono.rs:618-643`                                                                     |

> **External basis**: Go's official Code Review Comments explicitly states, "**Do not define an
> interface before there is a real use case**—without a real use case, it is difficult to determine
> whether the interface is necessary, let alone which methods it should have"
> (https://go.dev/wiki/CodeReviewComments ). Another statement in the same document, "**Good package
> names should not need renaming**," directly corresponds to Criterion C.

#### Prohibition Two: No Responsibility Accumulation

> **Decision (2026-10-03, ChenXu233)**: **Do not impose line-count, size, or file-size gates.** This
> repository's scaling problems are not solved with numbers, but through **semantic
> separation**—that is, "one module is responsible for one category of responsibility." The
> line-count ratchet proposal originally included in this section has been abandoned.

The correct response to scaling problems is to **redraw responsibility boundaries**, not to impose
numerical limits on those boundaries. The reasons are:

- `ir_gen.rs` has 8448 lines because it **simultaneously handles 6 unrelated responsibility
  categories** (symbol table / module-level globals / statement lowering / constant folding / loop
  iteration / call dispatch). After splitting it into 6 modules, each naturally contains only a few
  hundred lines—**no line-count rule is needed**.
- `From<BytecodeFile>` has 1400 lines because **a single `From` was used to move the entire file
  structure field by field**. After converting it to 82 `decode_<op>` functions, it naturally
  becomes smaller.
- Conversely, setting thresholds creates two bad outcomes: either it legitimizes an 8448-line file
  (by taking the maximum) or it creates pressure for a one-time remediation effort (by taking the
  median). **Both approaches treat the symptoms.**

| Criterion                                    | Content                                                                                                                                                                                                                          | Repository incident on which it is based                                                     |
| -------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| **A. Responsibility-category determination** | Does the new code belong to one of the target module's **existing responsibility categories**? If it belongs to the second category or beyond → violation; create a new module rather than continuing to add to the existing one | A single `ir_gen.rs` file handles 6 responsibility categories                                |
| **B. Bypassing the authoritative source**    | A table entry is added without updating the sole authoritative source (a hand-written copy bypassing `code_tables`) → violation                                                                                                  | Synonym table + parallel enums                                                               |
| **C. Boundary erosion**                      | This change introduces any cross-layer dependency (L2→L3, L4→L1/L2), `include!`, or cross-layer `pub(crate)` leakage → violation                                                                                                 | 2 occurrences of `operator_interfaces::spec()`, the sole `include!` (**resolved in P5 5.1**) |

Criterion A requires human judgment and cannot be mechanized—**this is precisely why it is more
important than a line-count rule**: a line-count rule can be circumvented by "splitting the file
into two 4000-line files," whereas responsibility classification cannot.

Criterion C can be mechanized; see the [Machine-Checkable Rule List](#machine-checkable-rule-list)
below.

> **External basis**: Go's official Code Review Comments explicitly rejects line-count rules:
> _"There should be no rule 'a function should not be more than N lines long'… the solution is to
> change function boundaries, not to start counting lines"_
> (https://go.dev/wiki/CodeReviewComments#short-functions ). **This repository adopts that
> position**—the only difference is that we have confirmed that "the boundaries were not drawn
> correctly" is the actual cause, so we define those boundaries in Criterion A rather than imposing
> a line-count threshold.

#### Prohibition Three: Patching Instead of Refactoring

| Criterion                     | Content                                                                                                                                                                        | Repository incident on which it is based  |
| ----------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------- |
| **A. Synonymous duplication** | The same behavior appears in ≥2 places (alias / conversion / stage wiring / error mapping) → violation; it must be moved into a shared layer                                   | Import aliases, stage wiring              |
| **B. Excessive fan-out**      | A single change requires synchronously modifying ≥3 existing synonymous mappings → **classified as an architectural change**; stop work and follow the design-document process | Synonym table + 3 sets of representations |
| **C. New entry point**        | Adding an "Nth entry/table entry" instead of registering it in the declarative stage table → violation                                                                         | 5 entry points wired independently        |

### Decision Procedure

**Every step is a decidable boolean condition. Stop as soon as one is hit.**

```
D0  门禁    本次改动是否触碰任何一张已存在的表（错误码/opcode/类型/入口阶段）？
             ├─ 是 → 能指出该表的唯一权威实现模块吗？
             │        ├─ 能 → 继续
             │        └─ 不能 → ⛔ 停止。先建立权威源
             └─ 否 → 继续
                    ↓
D1  防生造   去掉新概念后，能否用「既有概念 + 参数」表达同样的语义？
             ├─ 能 → ⛔ 禁止新增。理由记入 PR
             └─ 不能 → 继续
                    ↓
D2  防并行   新概念是否与某既有概念同语义（变体名重合 ≥ 半数）？
             ├─ 是 → 有 From/TryFrom 转换且机检吗？
             │        ├─ 有 → 继续
             │        └─ 无 → ⛔ 合并为一份（禁止用 import 别名区分）
             └─ 否 → 继续
                    ↓
D3  补丁?    依次判定，命中即止：
             1) 同一行为需在 ≥2 处复制？        → 是 → ⛔ 必须提到共享层
             2) 需要新增"第 6 个入口"？          → 是 → ⛔ 禁止手工接线，改为登记进阶段表
             3) 一次修改要改 ≥3 处同义映射？    → 是 → ⛔ 判定为架构变更，停工走设计文档
             4) 以上皆否                        → 允许局部补丁，但必须附带回归测试
                    ↓
D4  职责?    本次新增代码属于目标模块已有的职责类别吗？
             ├─ 否（第 2 类及以上）→ ⛔ 新建模块，或把该职责的现有代码一并搬过去
             └─ 是 → 合规
```

**Basis for D0**: `build.rs:19-55` has already implemented this pattern—`code_tables` is the
**sole** implementation point for parsing, validating, and comparing error codes. If `validate`
fails, it rejects the build with `panic!` and provides a `--fix` remediation command. **This is not
a new invention; it generalizes an existing pattern from "error codes only" to "all tables."**

**External basis for D1/D2**: Go's official guidance to "**not define an interface before there is a
real use case**" (https://go.dev/wiki/CodeReviewComments ) and to ensure that "**good package names
should not need renaming**" (https://go.dev/wiki/CodeReviewComments#imports ). D2 borrows RFC 2451's
uniqueness principle (https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html ).

**D4 is purely a human judgment and has no machine replacement**—this is why it is more important
than a line-count rule: a line-count rule can be circumvented by "splitting the file into two
4000-line files," whereas responsibility classification cannot. `ir_gen.rs` has 8448 lines because
it **simultaneously handles 6 unrelated responsibility categories**; after splitting it into 6
modules, each naturally contains only a few hundred lines, without requiring any numerical rule.

### Machine-Checkable Rule List

| Rule                                                                      | Implementation                                                                                                                                                                | External reference                                                                                                  |
| ------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------- |
| **Table consistency** (error codes / opcodes / type tables / test wiring) | Extend the existing `build.rs` gate: add table kinds to `code_tables`; run `parse` → `validate` → `panic!` on failure, with `--fix`                                           | `build.rs:19-55` in this repository is already an example                                                           |
| **Consistent stage sequences for 5 entry points**                         | Add a **declarative stage table** (`stage_table.rs`); all 5 entry points obtain their sequences from it; tests assert `"5 个入口产生的阶段序列 == 表"`                        | rustc's declarative `rustc_queries!` table (https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md ) |
| **Parallel enums without conversions**                                    | In CI, use `syn` to traverse every `enum`: if variant-name Jaccard similarity with an existing enum is ≥ 0.5 and no `From`/`TryFrom` exists anywhere in the repository → fail | RFC 2451's uniqueness principle (https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html )              |
| **Duplicate-concept detection**                                           | Scan the repository for `pub enum/struct` declarations with the same name and overlapping responsibilities; on a match, report `"二选一或写理由"`                             | Same as above                                                                                                       |
| **Uncompiled test subtrees**                                              | Scan with `walkdir`: if a directory contains `#[cfg(test)]` or a test-module file but its parent module has no corresponding `mod` declaration → fail                         | Same principle as `stage_table`                                                                                     |
| **Disambiguating import aliases**                                         | Count `use … as …` occurrences; exceeding the threshold requires a `// reason:` comment                                                                                       | Go, "Avoid renaming imports" (https://go.dev/wiki/CodeReviewComments#imports )                                      |
| **Boundary erosion** (Prohibition Two, Criterion C)                       | Ban `include!`; the count of cross-layer `pub(crate)` leakage may only decrease, never increase; ban reverse L2→L3 `use` dependencies                                         | rustc's unique crate ownership of providers                                                                         |

The most important rule is **"consistent stage sequences for 5 entry points"**—it directly changes
D3-2 from "relying on people to remember" into "the code does not compile unless it is in the
table." rustc's use of the declarative `rustc_queries!` table to replace an ordered pass pipeline is
the most mature solution to this problem
(https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md ).

> **Parts that cannot be copied directly**: The core benefit of rustc's query system is
> **incremental compilation and a dependency graph**. If YaoXiang does not require incremental
> compilation, copying the entire query engine would be overengineering. **Borrow only two layers**:
> ① a declarative stage table; ② a unique owner module for each stage.

### External Convention References

| Convention                                                                                                                          | Source                                                                                | Applicability to this repository                                                                                                          |
| ----------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------- |
| A compiler = a sequence of IRs distinguished by purpose (Token/AST/HIR/THIR/MIR/LLVM-IR), with each IR making clear "why it exists" | rustc-dev-guide https://rustc-dev-guide.rust-lang.org/overview.html                   | **High**. It directly establishes the threshold for "Any fourth type representation must justify which new purpose it serves"             |
| Directory name = pipeline stage name; the same construct name is reused across stages                                               | Same as above                                                                         | **High**. The top level of `src/` should be named by stage, not by "tools/miscellaneous"                                                  |
| **Do not organize a compiler as an ordered pass pipeline**; use a declarative query table with unique provider ownership            | rustc-dev-guide https://github.com/rust-lang/rustc-dev-guide/blob/master/src/query.md | **Highest**. This is the direct remedy for "5 entry points wired independently"                                                           |
| A central context object holds all queries and caches                                                                               | rustc-dev-guide                                                                       | Medium. It can serve as a reference for a unified compilation context; the benefit depends on whether incremental compilation is required |
| **Interfaces belong in consumer packages, not in implementation packages**                                                          | Go CodeReviewComments https://go.dev/wiki/CodeReviewComments#interfaces               | High. Suitable for determining which layer a new abstraction should descend into                                                          |
| **Do not define an interface before there is a real use case**                                                                      | Same as above                                                                         | **Highest**. This is the closest external expression of "no reinvention"                                                                  |
| **Avoid renaming imports for disambiguation**                                                                                       | https://go.dev/wiki/CodeReviewComments#imports                                        | **Highest**. Directly addresses the `AstBinOp`/`CEBinOp`/`B` aliases                                                                      |
| Avoid meaningless names such as `util` / `common` / `misc` / `api`                                                                  | https://go.dev/wiki/CodeReviewComments#package-names                                  | Medium                                                                                                                                    |
| **Leave mechanical problems to tools; documentation should cover only non-mechanical problems**                                     | Opening of CodeReviewComments                                                         | High. This determines the boundary between rules that should be mechanized                                                                |
| Uniqueness is enforced by the language: coherence guarantees "exactly one impl for any trait+type"                                  | RFC 2451 https://rust-lang.github.io/rfcs/2451-re-rebalancing-coherence.html          | **Highest**, at the conceptual level. It turns "duplicate definition" from a review topic into a machine invariant                        |
| One stage per file                                                                                                                  | Zig `lib/std/zig/` (https://github.com/ziglang/zig/tree/master/lib/std/zig )          | **Low**. See below                                                                                                                        |
| **Do not impose line-count or size rules**; "the solution is to change function boundaries, not to start counting lines"            | Go CodeReviewComments https://go.dev/wiki/CodeReviewComments#short-functions          | **Highest**. Already adopted by this repository (2026-10-03 decision)                                                                     |

### What Cannot Be Copied Directly

1. **Zig's "one stage per file" convention**. Zig's stage decomposition is clear (`Ast.zig` /
   `Parse.zig` / `AstGen.zig` / `Zir.zig`), but its **file sizes are completely out of
   control**—`AstGen.zig` is 576 KB, `Zir.zig` is 210 KB, and `Ast.zig` is 148 KB
   (https://github.com/ziglang/zig/tree/master/lib/std/zig ). **"Organize directories by stage" can
   be borrowed; "one stage per file" cannot.**
2. **Coherence / orphan rules**. RFC 2451 addresses **cross-crate** impl conflicts. This
   repository's 3 sets of type representations and 2 sets of operator enums are duplicate
   definitions **within a single crate**, so language-level coherence will not report an error; **a
   custom CI check must be built**.

### Code Review Checklist

Each PR's review must go through the following items one by one:

- [ ] **D0**: Does the change touch any existing table? Which module is that table's sole
      authoritative implementation?
- [ ] **D1**: Can the new concept be expressed through an existing concept plus parameters? If not,
      where is the rationale recorded?
- [ ] **D2**: Is it semantically equivalent to an existing concept? Where is the conversion? Is an
      import alias required?
- [ ] **D3**: Does the same behavior appear in ≥2 places? Was an entry point added rather than
      registered in the stage table? Must ≥3 synonymous mappings be changed?
- [ ] **D4**: Does the newly added code belong to one of the target module's **existing
      responsibility categories**, or is it the second category or beyond?
- [ ] Have the **boundaries** been eroded? Have cross-layer dependencies, `include!`, or cross-layer
      `pub(crate)` leakage been introduced?
- [ ] Are **mechanical problems** covered by tools (fmt / clippy / `build.rs` gates)? Does the
      review focus only on non-mechanical problems?

The final item directly adopts Go's division-of-responsibility principle: **leave mechanical
problems to tools and have reviews address only non-mechanical problems**
(https://go.dev/wiki/CodeReviewComments ).

## Detailed Design

### Deliverables

| File                                                                   | Content                                                                                                                          | Type                             |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- | -------------------------------- |
| The "Code Placement and Change Procedure" section of `CONTRIBUTING.md` | The D0–D4 decision procedure and the three prohibitions                                                                          | Documentation                    |
| `scripts/ci/check-concepts.py`                                         | Criteria A/B/C/D for Prohibition One (parallel representations, disambiguating aliases, synonym tables, insufficient call sites) | Gate script                      |
| `scripts/ci/check-fanout.py`                                           | Criteria A/B/C for Prohibition Three                                                                                             | Gate script                      |
| `scripts/ci/check-boundary.py`                                         | Criterion C for Prohibition Two (ban `include!`, cross-layer `pub(crate)` leakage may only decrease, ban L2→L3)                  | Gate script                      |
| Extension of `tools/code-tables`                                       | Registration of table kinds for D0                                                                                               | Reuse of existing infrastructure |

**There is no `baseline.toml`, no `clippy.toml` threshold configuration, and no `check-scale.py`.**
Scaling problems are solved through responsibility separation (Prohibition Two, Criterion A, human
judgment), without numerical gates.

### How Responsibility Categories Are Defined

Criterion A for D4 requires the fact of "which responsibility categories this module already has."
The approach is:

1. In the **target directory structure** in `01-routing.md`, every directory already specifies its
   responsibilities and boundary invariants—**this is the authoritative definition of responsibility
   categories**.
2. When submitting a PR, declare in the PR description "which responsibility under
   `<directory name>` the new code belongs to."
3. If the target directory's responsibility list has no corresponding entry → this responsibility is
   a new category. **Either expand the responsibility list (and explain why the code belongs there),
   or create a new directory.**

`check-boundary.py` handles the mechanical portion (cross-layer dependencies / `include!` /
`pub(crate)`), while responsibility assignment itself is judged by humans—**this is precisely why it
must be written into `CONTRIBUTING.md` rather than a script**.

## Implementation Essentials

| Step | Content                                                                                                                                                       | Acceptance criterion                                                                                                                                                                  |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1    | Write D0–D4 and the three prohibitions into `CONTRIBUTING.md`; reference responsibility categories from the directory-responsibility table in `01-routing.md` | Manual review passes                                                                                                                                                                  |
| 2    | Implement `check-concepts.py` (the four criteria for Prohibition One), and run it first against the **unmodified** code                                       | **It should report the existing 3 sets of operator enums and 2 sets of parallel type representations (including the `ir::Type` alias)**—the gate is effective only if it reports them |
| 3    | Implement `check-fanout.py` (Prohibition Three)                                                                                                               | **Intentionally adding a sixth entry-point-style wiring must fail**                                                                                                                   |
| 4    | Implement `check-boundary.py` (Prohibition Two, Criterion C)                                                                                                  | **Intentionally adding a reverse L2→L3 `use` dependency must fail**; record the initial `pub(crate)` leakage count                                                                    |
| 5    | Extend `tools/code-tables` to cover opcodes / type tables                                                                                                     | Deliberately introducing a zero-construction variant must fail (depends on T1 from P6)                                                                                                |

**Step 2 is the core acceptance criterion for this phase**: `check-concepts.py` must report the
known 2 sets of operator enums **on the currently unmodified code**. If it cannot, the criteria are
incorrectly designed and the gate is a false gate.

## Key Decisions and Rationale

- **Do not impose any line-count or size gates** (2026-10-03 decision)—adopt Go's official position
  (https://go.dev/wiki/CodeReviewComments#short-functions ). This repository's scaling problems
  arise because `ir_gen.rs` simultaneously handles 6 responsibility categories and
  `From<BytecodeFile>` stuffs the entire file structure into a single `From`—**remove the
  responsibilities and the numbers naturally become smaller; no numerical rules are needed**. The
  originally proposed `baseline.toml` ratchet and `clippy.toml` thresholds have both been abandoned.
- **The authoritative definition of responsibility categories belongs in the
  directory-responsibility table in `01-routing.md`**, not in this document—this prevents the two
  definitions from drifting apart.
- **Borrow only two layers of rustc's query system, not the engine**—a declarative stage table plus
  unique provider ownership. The query engine's core benefit is incremental compilation, which this
  repository does not require.
- **The coherence principle requires a custom implementation**—RFC 2451 governs cross-crate
  behavior, whereas this repository's problem is duplication within a single crate, which the
  language does not report.

### Rejected Directions

- **Line-count ratchet / `baseline.toml`**—this repository's scaling problems arise from
  insufficient responsibility separation. Setting a threshold would merely legitimize an 8448-line
  file or create pressure for a one-time remediation effort. **Abandoned.**
- **`clippy.toml`'s `too-many-lines-threshold` / clang-tidy's `readability-function-size`**—same
  rationale. **Abandoned.**
- **Copying rustc's query engine**—overengineering; borrow only the declarative table.

## Known Limitations and Risks

- **False positives in the criteria**: Criterion A for Prohibition One uses the heuristic
  "variant-name overlap ≥ half." Two genuinely unrelated enums may have colliding names, such as
  `Field`. Mitigation: allow exemptions through a `// reason:` comment.
- **Precision of `syn` analysis**: `syn` has limited ability to parse macro-expanded forms, so
  definitions generated across macros may be missed. Mitigation: the gate reports only "suspected"
  cases, which are then adjudicated by humans.
- **Responsibility classification cannot be mechanized**: Criterion A for Prohibition Two requires
  human judgment. This means that **it can only be enforced through review, not CI**—the greatest
  weakness of this mechanism. Mitigation: write the responsibility list into `01-routing.md` so it
  can be checked; use `check-boundary.py` to cover the mechanical portion (cross-layer dependencies
  / `include!` / `pub(crate)` leakage).
- **The gate may be circumvented**: a `// reason:` comment is a legitimate escape hatch. Mitigation:
  include the number of exemptions in the report produced by `check-boundary.py`.

> **All open questions originally listed in this section have been adjudicated.** See the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) for the item-by-item
> decisions (D1–D64). **This document leaves no pending items.**

## See Also

- [01-routing.md](01-routing.md) — **Authoritative definition of responsibility categories**
  (directory responsibilities and boundary-invariant table), dependency-direction rules, target
  directory structure, routing table C
- [02-stage-contract.md](02-stage-contract.md) — Declarative `Stage` table (landing point for
  D0/D3-2)
- [06-cleanup-inventory.md](06-cleanup-inventory.md) — Historical incidents to be cleaned up by this
  procedure
- [RFC-009a Borrow-Proof Pipeline](../../rfc/accepted/009a-borrow-proof-pipeline.md)
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — Normative
  source for the existing gates
- `build.rs:19-55` — Existing `panic!`-level gate example in this repository and direct basis for
  the D0/D0 gate pattern

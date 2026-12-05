---
title: 'Documentation Rules (docs-rules)'
description:
  'Classification rules (Diátaxis) and wiki-style writing conventions for YaoXiang documentation'
---

# Documentation Rules (docs-rules)

> This document is the **normative source** for the documentation rules. Before making changes, use
> [HOWTO.md](./HOWTO.md) (the unified manual; Section 2 covers documentation changes) as the
> preflight checklist. This document is at the same level as [coding-rules.md](./coding-rules.md):
> coding-rules governs code, whereas this document governs documentation.

## 0. Three Prohibitions (for Documentation)

These mirror the three prohibitions in coding-rules, and reviews reject changes on the same basis:

1. **Do not invent**: Before introducing a new term or documentation type, first prove that it does
   not overlap with any existing concept—check
   [docs/glossary.json](https://github.com/ChenXu233/yaoxiang/blob/main/docs/glossary.json), consult
   the classification table in §1, and grep the existing documentation.
2. **Do not accumulate responsibilities**: Each document must belong to exactly one quadrant and
   serve only one audience. Putting a reference table in a tutorial or design rationale in reference
   material is responsibility accumulation.
3. **Refactor; do not patch**: If the same content is duplicated in ≥2 places, a directory mixes two
   audiences, or a single change affects ≥3 places with synonymous wording—stop, adjust the
   structure first, and then write the content.

## 1. Classification Rules: Six Top-Level Directories, Six Audiences

The documentation site organizes user documentation according to the four quadrants of
[Diátaxis](https://diataxis.fr/), with two additional directories for the repository itself:

| Directory      | Quadrant                             | Audience           | Reader's question                                            | Form                               |
| -------------- | ------------------------------------ | ------------------ | ------------------------------------------------------------ | ---------------------------------- |
| `tutorial/`    | Tutorial (learning-oriented)         | Beginners          | “Take me through building my first thing”                    | A progressive course               |
| `guide/`       | Guide (task-oriented)                | Users              | “I need to complete X—how do I do it?”                       | A step-by-step checklist           |
| `reference/`   | Reference (information-oriented)     | Users              | “What exactly does X mean?”                                  | A lookup-style description         |
| `explanation/` | Explanation (understanding-oriented) | Curious readers    | “Why is it designed this way?”                               | An exposition                      |
| `dev/`         | — (Outside Diátaxis)                 | Contributors       | “I need to modify this repository—what rules must I follow?” | Rules, architecture, and workflows |
| `rfc/`         | — (Language governance)              | Language designers | “How are features of this kind decided on and proposed?”     | Proposal + status directory        |

`blog/` is for time-bound external narratives, and `archive/` is a cold store excluded from
publication; neither participates in the classification.

### Classification Decision Tree

1. Is the reader a **user** of the language or tool?
   - Yes → They want to **learn** (tutorial), **complete a task** (guide), **look something up**
     (reference), or **understand** (explanation)
   - No → 2
2. Does the reader want to **modify the compiler or repository**? → `dev/`
3. Is the reader **reviewing or proposing a language feature**? → `rfc/`

If a document does not yield a unique answer to this tree, it is serving two audiences—split it up
and place each part where it belongs.

### Commonly Confused Boundaries (Empirical Evidence)

| Content                                                                                    | Destination                   | Common misplacement                                             |
| ------------------------------------------------------------------------------------------ | ----------------------------- | --------------------------------------------------------------- |
| Command-line usage of `yx check`                                                           | `reference/check-command.md`  | `dev/design/check/`                                             |
| Design specification for `yx check` (zero-false-positive principle, incremental mechanism) | `dev/design/check/`           | `reference/`                                                    |
| Formatter rule provisions (implementation behavior specification)                          | `dev/design/formatter/`       | `reference/`                                                    |
| Command-line usage of `yx format`                                                          | `reference/format-command.md` | `dev/design/formatter/`                                         |
| Language philosophy and manifesto (evergreen discourse)                                    | `explanation/`                | `blog/` (blog is time-bound)                                    |
| Compiler architecture and implementation roadmap                                           | `dev/architecture/`           | `explanation/` (it is an operational manual, not an exposition) |
| Feature proposals and decision records                                                     | `rfc/`                        | `dev/` (an RFC's audience extends beyond contributors)          |

## 2. Language Style (Wiki-Style Writing)

This section draws on the core principles of Wikipedia's formatting manual and applies to all
directories; adjust person and tone slightly by quadrant (§2.4).

### 2.1 Prefer the Active Voice

- Write “The compiler reports E1001,” not “E1001 is reported by the compiler.”
- Use the passive voice only when the actor is unknown or unimportant.
- As a quick test, when a sentence uses a passive construction, ask “Who performed the action?” If
  there is an answer, rewrite the sentence in the active voice.

### 2.2 Definite Statements

- Write “`yx check` does not generate code,” not “`yx check` may not generate code.”
- Facts must be asserted. Uncertain content is acceptable in only two ways:
  - State a definite condition: “When `--watch` is enabled, `yx check` rechecks only affected
    files.”
  - Remove it, verify it, and then write it.
- Vague terms are forbidden: “may,” “perhaps,” “probably,” “basically,” and “to some extent.” Use
  “should” only to express an obligation (“You should run the tests”), never to express speculation.

### 2.3 Present Tense

- Write “The parser rejects empty modules,” not “The parser will reject empty modules.” The
  documentation describes the behavior of the current version.
- Exception: `rfc/draft/` and `rfc/review/` use “will” when describing proposals that have not yet
  been implemented; after a proposal is implemented, return to the present tense.

### 2.4 Person

- `reference/`, `explanation/`, and `rfc/`: Use impersonal statements (“The function returns
  Result”).
- `tutorial/` and `guide/`: Use the second person, “you” (“You run yx new”).
- `dev/`: Keep rule statements impersonal, but operational guidance may use “you”.
- Do not use “we” in any directory: write “Recommended” rather than “We recommend.”

### 2.5 One Idea per Sentence

- A sentence asserts only one thing; if it contains two assertions, write two sentences.
- Use a list for three or more parallel facts, rather than a long sentence.

### 2.6 Consistent Terminology

- Each concept must have only one name across the site. If earlier text says “ownership,” later text
  must not switch to a synonym such as “proprietary right.”
- Before introducing a term, check docs/glossary.json and its use in the existing documentation.
- Define a term on first occurrence or link to its definition.

### 2.7 Objective and Neutral

- Do not write “very simple,” “it only takes,” or “effortless.” When a reader gets stuck, such words
  amount to mockery.
- Do not use marketing terms such as “powerful,” “elegant,” or “seamless.” Replace them with
  verifiable facts: “Monomorphization occurs at compile time, with no runtime overhead.”
- When comparing other languages, state behavioral differences without evaluating which is better.

### 2.8 Verifiability

- Every behavioral assertion must be corroborated by code or a test; do not make an assertion that
  cannot be corroborated.
- Code examples must be executable: CI (`scripts/ci/check-docs-examples.py`) runs them. Mark an
  example that cannot run with `<!-- docs-example: skip -->` and explain why.

## 3. Structure and Mechanical Rules

- **frontmatter**: `title` is required (sidebar generation depends on it); `description` is
  recommended.
- **Headings**: Each document must have one H1. Begin the body at H2, and do not skip levels.
- **Links**: All internal links must use a relative path to the target file, not an absolute site
  path. The build configuration uses `ignoreDeadLinks: false`; dead links cause the build to fail.
- **Do not write line numbers**: Line numbers drift after any change, whereas `check-docs-refs.py`
  only validates whether the path resolves. Locate content with semantic descriptions (“the arm in
  `ir_gen` that gets the span of `Expr::Cast`”); if a line number is truly needed, retrieve it again
  from the referenced revision (`git show <rev>:<file>`). **Exception**: Build-generated error-code
  reference pages include `file:line` emission-point anchors—the generator calculates line numbers
  from the current source at build time, so they are always up to date.
- **Moving a file = changing the URL**: You must simultaneously update all site-wide references,
  both sidebar configurations, the `en/` mirror, scripts that reference the path, and AGENTS.md. See
  Section 2, “The Six Synchronization Steps for Moving Documentation,” in [HOWTO.md](./HOWTO.md) for
  the complete procedure.
- **Formatting**: Table alignment and blank lines in fenced blocks are enforced by prettier
  (`docs/.prettierrc.json`) and markdownlint.
- **Chinese–English mirrors**: zh is the source language, and en is synchronized by the translation
  workflow. After adding or moving a zh file, the path on the en side must be identical.
  **Exception**: Error-code reference pages are not committed to the repository; both the zh and en
  versions are generated at build time by `scripts/docs/gen-error-code-docs.py` (the text comes from
  `locales/zh.json` and `locales/en.json`, respectively) and do not pass through the translation
  workflow.

## 4. Responsibilities of Directory Index Pages

Each top-level directory's `index.md` answers two questions: “What does this directory include, and
what does it exclude?” The index page points to this rule and does not separately maintain a content
list—any hand-written list will inevitably become outdated (the same applies to `rfc/TRACKING.md`,
the sole authority for RFC status, which is generated by a script).

## 5. Authority Chain and Prerequisites for Modification

**The authority chain is one-way**: RFC (establishes the basis) → SPEC / specifications / design
documents. A SPEC may state, “See RFC-xxx for the design rationale”; **an RFC must not use a SPEC as
its basis**—once an RFC depends on a SPEC, the SPEC can no longer be changed, and the design
authority is hollowed out.

**Before modifying documentation, you must read three things**:

1. **Upstream design**: Identify the RFC and the decision from which the document being changed
   derives its conclusions ([RFC-039](../rfc/accepted/039-compiler-architecture.md) and the
   supplementary documents under `architecture/`, or a topical RFC for the relevant area). If you
   cannot identify it, this change has no basis.
2. **Peer documents at the same level**: Check whether the same table or set of terms is already
   defined elsewhere—writing the same content in two places is a variant of §0’s “Do not invent.”
3. **The non-negotiable rules in [commit-convention.md](./commit-convention.md) and
   [coding-rules.md](./coding-rules.md).**

**Write corrections in place**: When documentation does not match the facts, directly revise the
body text to match the facts and delete the outdated wording; do not preserve comparisons such as
“formerly X, now Y” or “Errata”—the history is in Git, and readers should not have to read the
incorrect version before the correct one.

**Criterion**: Every added or modified sentence must be able to answer, “Who must do what under
which conditions?” If it cannot, it is explanatory text and should go in the RFC’s “Motivation”
section rather than the normative body.

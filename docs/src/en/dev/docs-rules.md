---
title: 'Documentation Rules (docs-rules)'
description:
  'Classification rules (Diátaxis) and wiki-style editorial guidelines for YaoXiang documentation'
---

# Documentation Rules (docs-rules)

This document specifies the classification, writing style, structural constraints, and chain of
authority for repository documentation. Read this document before editing documentation; for the
sequence of operations, self-check checklist, and pre-commit commands, see Section 2 of the
[Implementer's Manual (HOWTO.md)](./HOWTO.md). For code change rules, see
[Coding Rules (coding-rules.md)](./coding-rules.md).

## 0. Three Prohibitions

1. Do not coin terminology: Before introducing a new term, document type, or directory, consult
   [docs/glossary.json](https://github.com/ChenXu233/yaoxiang/blob/main/docs/glossary.json) and the
   classification table in Section 1, and grep existing documentation; use the established name for
   an existing concept.
2. Do not accumulate responsibilities: A document belongs to only one quadrant and serves only one
   kind of reader. Do not insert reference tables into tutorials, and do not include design
   rationale in reference documentation.
3. Maintain content in only one place: When the same content is duplicated in ≥2 locations, a
   directory mixes two kinds of readers, or a change requires modifying ≥3 synonymous formulations,
   first consolidate the duplicate content or adjust the structure, and only then write the new
   content.

## 1. Classification Rules: Six Top-Level Directories, Six Audiences

The documentation site organizes user documentation according to the four quadrants of
[Diátaxis](https://diataxis.fr/), with two additional directories aimed at the repository itself:

| Directory      | Quadrant                             | Audience           | The Reader's Question                                          | Document Form                      |
| -------------- | ------------------------------------ | ------------------ | -------------------------------------------------------------- | ---------------------------------- |
| `tutorial/`    | Tutorial (learning-oriented)         | Beginners          | “Take me through creating my first thing”                      | Progressive course                 |
| `guide/`       | Guide (task-oriented)                | Users              | “I need to complete X; how do I do it?”                        | Step-by-step checklist             |
| `reference/`   | Reference (information-oriented)     | Users              | “What does X mean exactly?”                                    | Lookup-style description           |
| `explanation/` | Explanation (understanding-oriented) | Curious readers    | “Why is it designed this way?”                                 | Expository prose                   |
| `dev/`         | Outside Diátaxis                     | Contributors       | “I want to change this repository; which rules must I follow?” | Rules, architecture, and workflows |
| `rfc/`         | Language governance                  | Language designers | “How is this feature decided on and proposed?”                 | Proposals and status directory     |

`blog/` is an external-facing narrative organized chronologically, while `archive/` is cold storage
excluded from publication; neither `blog/` nor `archive/` participates in the classification above.

### Decision Order

1. Is the reader a user of the language or tool?
   - Wants to learn → `tutorial/`
   - Wants to build something → `guide/`
   - Wants to verify something → `reference/`
   - Wants to understand → `explanation/`
2. Does the reader need to modify the compiler or repository? Yes → `dev/`.
3. Is the reader reviewing or submitting a language feature? Yes → `rfc/`.
4. If the document still cannot be assigned uniquely to any of the directories above, it serves two
   audiences: split it first, then place each part in its respective directory.

### Ambiguous Boundaries

| Content                                                                                    | Home                          | Do Not Place Here                                                          |
| ------------------------------------------------------------------------------------------ | ----------------------------- | -------------------------------------------------------------------------- |
| Command-line usage of `yx check`                                                           | `reference/check-command.md`  | `dev/design/check/`                                                        |
| Design specification for `yx check` (zero-false-positive principle, incremental mechanism) | `dev/design/check/`           | `reference/`                                                               |
| Formatting rule text (implementation behavior specification)                               | `dev/design/formatter/`       | `reference/`                                                               |
| Command-line usage of `yx format`                                                          | `reference/format-command.md` | `dev/design/formatter/`                                                    |
| Language philosophy and manifesto (evergreen discourse)                                    | `explanation/`                | `blog/` (time-based narrative)                                             |
| Compiler architecture and implementation roadmap                                           | `dev/architecture/`           | `explanation/` (an operations manual; it does not carry explanatory prose) |
| Feature proposals and final decision records                                               | `rfc/`                        | `dev/` (the audience extends beyond contributors)                          |

## 2. Writing Style (Wiki-Style Writing)

The writing style follows core practices from the Wikipedia Manual of Style and applies to all
directories; adjust person and tone slightly according to the quadrant (see Section 2.4).

### 2.1 Prefer the Active Voice

- Write “The compiler reports E1001,” not “E1001 is reported by the compiler.”
- Use the passive voice only when the actor is unknown or unimportant.
- When a sentence contains a passive construction such as “by” or “is achieved through,” first ask
  “Who does it?” If there is an answer, recast the sentence in the active voice.

### 2.2 Definitive Statements

- Write “yx check does not generate code,” not “yx check may not generate code.”
- Facts must be asserted. Uncertain content has only two legitimate forms:
  - Provide the conditions under which it holds, for example, “When `--watch` is enabled, yx check
    rechecks only affected files”;
  - Remove it, then write it after verification.
- Vague terms are prohibited: “may,” “perhaps,” “probably,” “basically,” and “to some extent.”
  “Should” expresses only an obligation (“You should run the tests”), not conjecture.

### 2.3 Present Tense

- Write “The parser rejects empty modules,” not “The parser will reject empty modules.”
- Exception: When `rfc/draft/` and `rfc/review/` describe proposals that have not yet been
  implemented, use “will”; after the proposal is implemented, return to the present tense.

### 2.4 Person

- `reference/`, `explanation/`, and `rfc/`: Use impersonal statements (“The function returns
  Result”).
- `tutorial/` and `guide/`: Use the second person, “you” (“You run yx new”).
- `dev/`: Use impersonal statements for rule provisions; operational guidance may use “you.”
- No directory uses “we”; write “Recommended” instead of “We recommend.”

### 2.5 One Idea per Sentence

- A sentence asserts only one thing; if it contains two assertions, write two sentences.
- Use a list for three or more parallel facts, not a long sentence.

### 2.6 Consistent Terminology

- The same concept has only one name throughout the site. If an earlier passage says “ownership,” do
  not replace it with another synonym later.
- Before introducing a new term, consult `docs/glossary.json` and its use in existing documentation.
- On the first occurrence of a term, provide a definition or link to one.

### 2.7 Objective Neutrality

- Do not write “very simple,” “all you need is,” or “effortless”; when a reader gets stuck, these
  terms are condescending.
- Do not use marketing terms such as “powerful,” “elegant,” or “seamless.” Express verifiable facts
  instead, for example, “Compile-time monomorphization with no runtime overhead.”
- When comparing other languages, state behavioral differences without evaluating which is better.

### 2.8 Verifiability

- Every behavioral assertion must be verifiable through code or tests; do not include assertions
  that cannot be verified.
- Code examples must be executable: `scripts/ci/check-docs-examples.py` runs these examples. Mark
  examples that cannot run with `<!-- docs-example: skip -->` and explain why.

### 2.9 Clear References

- Pronouns (“it,” “its,” “the aforementioned,” “this,” “the former,” and “the latter”) must uniquely
  identify a specific thing stated in the sentence or immediately preceding text; if multiple
  candidates exist, repeat the specific name instead of using a pronoun.
- “This document,” “this page,” “the preceding text,” “the following text,” and “the aforementioned”
  cannot serve alone as reference objects. When referring to a rule, section, or document, write its
  full name and section title, for example, “Section 5, ‘Authority Chain and Preconditions for
  Modification’ of the Documentation Rules,” not “see Section 5,” which leaves readers guessing
  which document is meant.
- Delete any “it,” “this,” or “the” that has no referent; when a sentence lacks a subject, supply
  the specific actor or object.

## 3. Structural and Mechanical Rules

- **Frontmatter**: `title` is required (sidebar generation depends on `title`); `description` is
  recommended.
- **Headings**: Use one H1 per document, start the body at H2, and do not skip heading levels.
- **Links**: Use relative paths to target files for internal links, not absolute site paths. The
  build configuration uses `ignoreDeadLinks: false`; dead links cause the build to fail.
- **Do not include line numbers**: Line numbers drift with every change, while
  `scripts/ci/check-docs-refs.py` only verifies whether a path can be resolved. Locate content
  through semantic descriptions, for example, “the branch in `ir_gen` that retrieves the span of
  `Expr::Cast`”; if line numbers are truly necessary, retrieve them again at the referenced revision
  (`git show <rev>:<file>`). Exception: build-generated error-code reference pages include
  `file:line` emission-point anchors, and the generator calculates the line numbers from the current
  source during the build.
- **Moving a file = changing a URL**: Following Section 2, “Six Synchronization Steps for Moving
  Documentation,” of the [Implementer's Manual (HOWTO.md)](./HOWTO.md), synchronize all references,
  the sidebar configuration, the `en/` mirror, related scripts, and `AGENTS.md`.
- **Formatting**: Table alignment and code-fence spacing are checked by the pre-formatting tool and
  markdownlint. See `docs/.prettierrc.json` and `docs/.markdownlint.jsonc` for the configuration.
- **Chinese-English mirrors**: Chinese is the source language, and English is synchronized by the
  translation workflow. After adding or moving a Chinese file, its path on the `en/` side must match
  the Chinese side. Exception: error-code reference pages are not checked into the repository; both
  the Chinese and English versions are generated during the build by
  `scripts/docs/gen-error-code-docs.py`, with their wording taken separately from `locales/zh.json`
  and `locales/en.json`, without going through the translation workflow.
- **Determine structural correctness from the rendered output**: Heading hierarchy, code-block
  boundaries, and anchor navigation are judged by the `dist/**/*.html` produced by
  `pnpm docs:build`. Source line-count statistics and the translation structure reconciliation
  script (`scripts/check-translation-structure.mjs`) are used only to detect differences; they
  cannot determine whether the Chinese source or the English mirror contains the error.
- **Placeholders**: VitePress's Vue compiler treats bare angle brackets as elements and reports
  `Element is missing end tag`; markdownlint does not check this class of error. Always place
  placeholders in backticks.

## 4. Responsibilities of Directory Index Pages

The `index.md` page of each top-level directory answers two questions: “What does this directory
include, and what does it exclude?” The index page links to these rules and does not maintain a
hand-written content list; such a list inevitably becomes outdated. The sole authoritative file for
RFC status is `rfc/TRACKING.md`, which is generated by a script.

## 5. Chain of Authority and Preconditions for Modification

The chain of authority is one-directional: RFC (establishes the basis) → SPEC / specifications /
design documents. An SPEC may state, “For design rationale, see RFC-xxx”; an RFC must not use an
SPEC as its basis, because that would constrain the RFC and make it impossible to modify the SPEC.

Before modifying documentation, read the following three items:

1. Upstream design: Identify the decision in the RFC that corresponds to the change and the related
   design document for that area (see the
   [Compiler Architecture Documentation Index](./architecture/index.md) and
   [RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md)). If you cannot
   identify them, the change has no basis.
2. Adjacent peer documents: Determine whether the same table or set of terms has already been
   defined elsewhere. Defining them in both places is duplication covered by “Do not coin
   terminology” in Section 0.
3. The red lines in [Commit Convention (commit-convention.md)](./commit-convention.md) and
   [Coding Rules (coding-rules.md)](./coding-rules.md).

When documentation conflicts with the facts, change the body directly to match the facts and remove
the old wording. Do not retain comparisons such as “formerly ... now ...” or “errata”; history is
preserved in git.

Criterion: Every sentence added or modified in normative text must be able to answer “who, under
what conditions, must do what.” Explanatory text that cannot answer this question belongs in the
RFC's motivation section or `explanation/`, not in normative text.

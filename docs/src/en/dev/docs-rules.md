---
title: 'Documentation Rules (docs-rules)'
description:
  'YaoXiang documentation classification rules (Diátaxis) and wiki-style language conventions'
---

# Documentation Rules (docs-rules)

This document defines the classification, language style, structural constraints, and authority
chain for repository documentation. Before changing documentation, read this document; see Section 2
of the [Implementer's Manual (HOWTO.md)](./HOWTO.md) for the operation sequence, self-check
checklist, and pre-commit commands. Code change rules are in the
[Code-Writing Rules (coding-rules.md)](./coding-rules.md).

## 0. Three Prohibitions

1. Do not invent: Before adding a term, documentation type, or directory, check
   [docs/glossary.json](https://github.com/ChenXu233/yaoxiang/blob/main/docs/glossary.json) and the
   classification table in Section 1, and grep existing documentation; reuse existing names for
   existing concepts.
2. Do not accumulate responsibilities: A document belongs to only one quadrant and serves only one
   kind of reader. Tutorials do not include reference tables, and reference documentation does not
   explain design rationale.
3. Maintain the same content in only one place: Before writing new content, merge duplicate content
   or adjust the structure when the same content is duplicated in ≥2 places, a directory mixes two
   audiences, or a single change requires modifying ≥3 synonymous statements.

## 1. Classification Rules: Six Top-Level Directories, Six Audiences

The documentation site organizes user documentation according to the four quadrants of
[Diátaxis](https://diataxis.fr/), with two additional directories aimed at the repository itself:

| Directory      | Quadrant                             | Audience           | Reader's question                                              | Document form                      |
| -------------- | ------------------------------------ | ------------------ | -------------------------------------------------------------- | ---------------------------------- |
| `tutorial/`    | Tutorial (learning-oriented)         | Beginners          | “Walk me through building the first thing”                     | Progressive course                 |
| `guide/`       | Guide (task-oriented)                | Users              | “I want to complete X; how do I do it?”                        | Step-by-step checklist             |
| `reference/`   | Reference (information-oriented)     | Users              | “What does X mean exactly?”                                    | Lookup-oriented description        |
| `explanation/` | Explanation (understanding-oriented) | Curious readers    | “Why is it designed this way?”                                 | Expository prose                   |
| `dev/`         | Outside Diátaxis                     | Contributors       | “I want to modify this repository; which rules must I follow?” | Rules, architecture, and workflows |
| `rfc/`         | Language governance                  | Language designers | “How is this feature decided, and how do I propose one?”       | Proposals and status directory     |

`blog/` is a public-facing narrative organized chronologically, and `archive/` is cold storage
excluded from publication; `blog/` and `archive/` do not participate in the classification above.

### Decision Order

1. Is the reader a user of the language or tool?
   - Wants to learn → `tutorial/`
   - Wants to build something → `guide/`
   - Wants to look something up → `reference/`
   - Wants to understand → `explanation/`
2. Does the reader need to modify the compiler or repository? Yes → `dev/`.
3. Is the reader reviewing or submitting a language feature? Yes → `rfc/`.
4. If the document still cannot be assigned uniquely to one of the directories above → it serves two
   audiences: split it first, then place each part in the appropriate directory.

### Commonly Confused Boundaries

| Content                                                                                    | Destination                   | Do not put it here                                           |
| ------------------------------------------------------------------------------------------ | ----------------------------- | ------------------------------------------------------------ |
| Command-line usage of `yx check`                                                           | `reference/check-command.md`  | `dev/design/check/`                                          |
| Design specification for `yx check` (zero-false-positive principle, incremental mechanism) | `dev/design/check/`           | `reference/`                                                 |
| Formatting rules (implementation behavior specification)                                   | `dev/design/formatter/`       | `reference/`                                                 |
| Command-line usage of `yx format`                                                          | `reference/format-command.md` | `dev/design/formatter/`                                      |
| Language philosophy and manifestos (evergreen discourse)                                   | `explanation/`                | `blog/` (time-bound narrative)                               |
| Compiler architecture and implementation plan                                              | `dev/architecture/`           | `explanation/` (operating manual; does not carry exposition) |
| Feature proposals and finalized decision records                                           | `rfc/`                        | `dev/` (audience extends beyond contributors)                |

## 2. Language Style (Wiki-Style Writing)

Language style follows the core practices of the Wikipedia Manual of Style and applies to all
directories; person and tone are adjusted slightly by quadrant (see 2.4).

### 2.1 Prefer Active Voice

- Write “The compiler reports E1001,” not “E1001 is reported by the compiler.”
- Use passive voice only when the actor is unknown or unimportant.
- When a sentence uses a passive construction such as “is reported,” “is done by,” or “is achieved
  through,” first ask, “Who did it?” If there is an answer, rewrite it in the active voice.

### 2.2 Definitive Statements

- Write “yx check does not generate code,” not “yx check may not generate code.”
- Facts must be asserted. There are only two acceptable ways to handle uncertain content:
  - State the conditions under which the content holds, for example, “When `--watch` is enabled, yx
    check rechecks only affected files”;
  - Remove it and write it after verification.
- Do not use vague words such as “may,” “perhaps,” “probably,” “basically,” or “to some extent.” Use
  “should” only to express an obligation (“You should run the tests”), not speculation.

### 2.3 Present Tense

- Write “The parser rejects empty modules,” not “The parser will reject empty modules.”
- Exception: When `rfc/draft/` and `rfc/review/` describe a proposal that has not yet been
  implemented, use “will”; after the proposal is implemented, return to present tense.

### 2.4 Person

- `reference/`, `explanation/`, `rfc/`: Use impersonal statements (“The function returns Result”).
- `tutorial/`, `guide/`: Use second person, “you” (“You run yx new”).
- `dev/`: Use impersonal voice for rules; operational instructions may use “you”.
- No directory uses “we”; write “We recommend” as “Recommended”.

### 2.5 One Idea per Sentence

- A sentence asserts only one thing; if it contains two assertions, use two sentences.
- Use a list for three or more parallel facts, not a long sentence.

### 2.6 Consistent Terminology

- A concept has only one name across the entire site. If earlier text uses “ownership,” later text
  must not switch to a synonym such as “ownership rights.”
- Before adding a term, check `docs/glossary.json` and existing usage in the documentation.
- Define a term at its first occurrence or link to its definition.

### 2.7 Objective and Neutral

- Do not write “very simple,” “only need to,” or “effortless”; when a reader is stuck, these words
  are condescending.
- Do not use marketing words such as “powerful,” “elegant,” or “seamless.” Express verifiable facts,
  for example, “Compile-time monomorphization, with no runtime overhead.”
- When comparing other languages, state behavioral differences, not judgments of superiority.

### 2.8 Verifiability

- Every behavioral assertion must be verifiable by code or tests; do not write assertions that
  cannot be verified.
- Code examples must be executable: `scripts/ci/check-docs-examples.py` runs these examples. Mark
  examples that cannot run with `<!-- docs-example: skip -->` and provide a reason.

### 2.9 Clear References

- Pronouns and demonstratives (“it,” “its,” “this,” “the aforementioned,” “the former,” and “the
  latter”) must refer unambiguously to a specific thing in the sentence or immediately preceding
  text; if multiple candidates exist, repeat the specific name instead of using a pronoun.
- “This document,” “this page,” “the above,” “the following,” and “the foregoing” cannot serve as
  reference targets on their own; when referring to a rule, section, or document, write its full
  name and section title, for example, “Documentation Rules, Section 5, ‘Authority Chain and
  Preconditions for Changes’,” rather than “see Section 5” and leaving the reader to guess which
  document it belongs to.
- Delete “it,” “this,” and “the aforementioned” when they have no referent; when a sentence lacks a
  subject, add the specific actor or object.

### 2.10 Positive, Direct User-Facing Copy

Reader-facing body copy (`tutorial/`, `guide/`, `reference/`, `explanation/`, accepted RFCs, and
language specifications) should contain only currently valid facts and practices. Default to
positive guidance: first tell readers how they can write it and what result they will get; then,
when a limitation must be explained, provide the trigger conditions and outcome.

- **Do not write defensive negations**: Remove sentences such as “does not mean…,” “is not equal
  to…,” “rather than…,” or “is not…” that preemptively excuse hypothetical misunderstandings; also
  do not organize an entire paragraph by repeatedly stacking “cannot,” “must not,” or “do not
  think.” When expressing a constraint, prefer a positive sentence or an actionable instruction:
  - Do not write: “After `x = 10`, it cannot be modified.”
  - Write: “When you need to modify the variable, declare a writable binding with `mut`.”
  - Do not write: “This is iteration, not recursion.”
  - Write: “Iteration processes sequence elements one at a time; recursion is performed by a
    function calling itself.” (Write this only when the distinction itself is informative.)
- **Write only the information readers need**: Do not add assumptions, boundary reminders, or
  disclaimers that ordinary readers would not think of. When a technical constraint genuinely
  affects what readers should do, state directly “what happens under what conditions,” without
  expanding defensive negative reasoning.
- **Do not use errata-style explanations**: Replace incorrect wording directly with the currently
  correct content; do not retain process narratives such as “formerly… now changed to…,”
  “previously… now…,” “the old version once…,” or “testing reported E…”. Put implementation
  limitations, temporary gaps, and defect tracking in `dev/` documentation, issues, or commit
  messages, not in reader-facing documentation. Retain old content only when the document itself
  serves a historical or correctness-comparison purpose (such as `archive/`, historical discussion,
  or an incorrect example immediately followed by an explanation of why it is wrong).
- **Do not use callouts to carry substantive conclusions**: Tutorials and specifications must not
  rely on “Note,” “Tip,” “💡,” “⚠️,” or small tip boxes to carry substantive conclusions. Integrate
  facts into the main sentence when possible; delete reminders that do not change what readers do.
  Use warning boxes only for current technical constraints that change what readers do.
- **Make every reference explicit**: Follow 2.9, “Clear References”; rewrite dangling “this one,”
  “which one,” “this,” and “it” as concrete nouns.

## 3. Structural and Mechanical Rules

- **Frontmatter**: `title` is required (sidebar generation depends on `title`); `description` is
  recommended.
- **Headings**: Each document has one H1, the body starts at H2, and heading levels must not be
  skipped.
- **Links**: Use relative paths to target files for internal links; do not use absolute site paths.
  The build configuration `ignoreDeadLinks: false` makes dead links fail the build.
- **Do not write line numbers**: Line numbers drift after any change, while
  `scripts/ci/check-docs-refs.py` only checks whether paths can be resolved. Locate content with
  semantic descriptions, for example, “the branch in `ir_gen` that obtains the span for
  `Expr::Cast`”; if line numbers are truly necessary, retrieve them again from the referenced
  revision (`git show <rev>:<file>`). Exception: error-code reference pages generated during the
  build contain `file:line` emission-point anchors, and the generator calculates line numbers from
  the current source at build time.
- **Moving a file = changing a URL**: Follow Section 2, “Six Synchronizations When Moving
  Documents,” of the [Implementer's Manual (HOWTO.md)](./HOWTO.md) to synchronize site-wide
  references, sidebar configuration, the `en/` mirror, related scripts, and `AGENTS.md`.
- **Formatting**: The pre-formatting tool and markdownlint check table alignment and blank lines in
  code fences; see `docs/.prettierrc.json` and `docs/.markdownlint.jsonc`.
- **Chinese–English mirror**: Chinese is the source text, and English is synchronized through the
  translation workflow. After adding or moving a Chinese file, the path on the `en/` side must match
  the Chinese side. Exception: error-code reference pages are not stored in the repository; both the
  Chinese and English versions are generated during the build by
  `scripts/docs/gen-error-code-docs.py` (with text taken from `locales/zh.json` and
  `locales/en.json`, respectively), without going through the translation workflow.
- **Use the rendered output to judge structural correctness**: Heading hierarchy, code-block
  boundaries, and whether anchors work are judged by the `dist/**/*.html` produced by
  `pnpm docs:build`. The source line-count statistics and translation-structure reconciliation
  script (`scripts/check-translation-structure.mjs`) only detect differences; they cannot determine
  whether the Chinese source or the English mirror is wrong.
- **Placeholders**: Bare angle brackets are treated as elements by VitePress's Vue compiler and
  produce `Element is missing end tag`; markdownlint does not check this type of error. Always
  enclose placeholders in backticks.

## 4. Responsibilities of Directory Index Pages

Every top-level directory's `index.md` answers two questions: “What belongs in this directory, and
what does not?” The index page points to this rule and does not maintain a handwritten list of
contents; a handwritten list inevitably becomes outdated. The sole authoritative file for RFC status
is `rfc/TRACKING.md`, which is generated by a script.

## 5. Authority Chain and Preconditions for Changes

The authority chain is one-way: RFC (establishes the basis) → SPEC / specification / design
document. A SPEC may state, “For the design basis, see RFC-xxx”; an RFC must not use a SPEC as its
basis, because the RFC would then be constrained by the SPEC and could no longer modify the SPEC.

Read the following three items before changing documentation:

1. Upstream design: Which decision in which RFC corresponds to this change, and the accompanying
   design document for that domain (entry points:
   [Compiler Architecture Documentation Index](./architecture/index.md) and
   [RFC-039 Compiler Architecture](../rfc/accepted/039-compiler-architecture.md)). If you cannot
   state these, the change has no basis.
2. Adjacent documents at the same level: Whether the same table or group of terms has already been
   defined elsewhere. Defining them in two places is duplication prohibited by Section 0, “Do Not
   Invent.”
3. The red lines in the [Commit Convention (commit-convention.md)](./commit-convention.md) and
   [Code-Writing Rules (coding-rules.md)](./coding-rules.md).

When you find that documentation does not match reality, change the body directly to the facts and
delete the old wording; do not retain “formerly… now changed to…” or “errata” comparisons; history
is preserved in git.

Criterion: Every sentence added or modified in the normative body must be able to answer “who, under
what conditions, must do what.” Put explanatory text that cannot answer this question in the RFC's
motivation section or `explanation/`, not in the normative body.

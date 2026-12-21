---
title: 'RFC-038: Statement Termination & Newline Rules'
author: 'ChenXu233'
created: '2026-08-05'
updated: '2026-08-05'
issue: '#258'
issues_impl:
  - '#258'
status: 'Accepted'
---

# RFC-038: Statement Termination & Newline Rules

## Abstract

Define YaoXiang's **statement termination rules**: use **newlines as the primary boundary**, with
**unclosed delimiters, a binary operator at the end of a line, and `.` at the beginning of a line
(chained continuation)** as explicitly defined continuation exceptions; `(` and `[` at the beginning
of a line **never join the preceding statement**. `;` is retained as an explicit separator (for
multiple statements on one line).

This RFC also fills the specification gap in `syntax.md`, which has never defined a statement
terminator, and fixes the known parser defect in which leading `(` `[` `.` are absorbed into the
suffix of the preceding statement.

## Motivation

### Why is this feature needed?

YaoXiang's `;` is entirely optional (the parser contains 14 instances of `skip(Semicolon)`), but
**newlines have never been defined as statement boundaries**: the lexer discards newlines, and the
parser's sole criterion for a statement boundary is that the "expression Pratt loop stops
naturally"—that is, "whether the next token can continue the expression." This leads to:

1. **Inconsistent behavior**: a newline followed by an identifier/literal → terminates normally; a
   newline followed by `(` `[` `.` → is absorbed as a suffix of the preceding expression
   (call/index/field access)
2. **Valid statements are silently corrupted**: `(c, d) = (3, 4)` destructuring becomes
   `1(c, d) = (3, 4)`, producing a misleading E1001; `f()(2)` and `1[99]` do not even report an
   error, and the statement simply vanishes
3. **Specification gap**: `syntax.md` §2.9 `Block ::= '{' Stmt* Expr? '}'` does not define a
   separator between Stmt elements; the §1.2 separator table contains only `( ) { } ,`

### Current Problems

| Code Within a Block         | Current AST                                      | Result                                           |
| --------------------------- | ------------------------------------------------ | ------------------------------------------------ |
| `x = 1` ⏎ `(c, d) = (3, 4)` | `Assign x = BinOp(Assign, Call(1,[c,d]), Tuple)` | E1001 points to the innocent `c`                 |
| `x = f()` ⏎ `(2)`           | `Call(Call(f),[2])`                              | **Silent** (statement vanishes)                  |
| `x = 1` ⏎ `[99]`            | `Index(1,99)`                                    | **Silent**                                       |
| `x = 1` ⏎ `.println("hi")`  | `Call(Field(1),["hi"])`                          | E1053                                            |
| `x = 1 +` ⏎ `2`             | `BinOp(Add)`                                     | ✅ Valid (but has no basis in the specification) |
| `x = (1,` ⏎ `2)`            | `Tuple`                                          | ✅ Valid (but has no basis in the specification) |

## Proposal

### Core Design

**Primary rule: a newline terminates a statement.**

**Continuation exceptions (three groups, all with precedent in mainstream languages):**

| #   | Exception                                | Rule                                                                                                             | Precedent    |
| --- | ---------------------------------------- | ---------------------------------------------------------------------------------------------------------------- | ------------ |
| 1   | **Unclosed delimiters**                  | When the nesting depth of `(` `[` `{` is > 0, a newline does not terminate the statement (implicit continuation) | Python/Scala |
| 2   | **Binary operator at the end of a line** | A line ending with a binary operator → continuation                                                              | Swift/Scala  |
| 3   | **Leading `.` chained continuation**     | The line begins with `.` and the previous line ends with an identifier/`)`/`]` → continuation                    | Swift        |

**Never merge (the biggest lesson from JS):**

- A leading `(` or `[` → **always starts a new statement**. JS's famous pitfall (`a\n(b)` → `a(b)`
  call) is especially dangerous in YaoXiang: tuple destructuring `(a, b) = ...`, spawn, and tuple
  literals are all statements that begin with an opening parenthesis.
- A leading binary/unary operator (`+` `-` `*`, etc.) → starts a new statement. Continuation with an
  operator at the end of a line already covers common wrapping styles. Continuation with a leading
  operator (Scala 3 prefix operators) introduces unary/infix ambiguity and is therefore not adopted.
  If wrapping is needed, wrap the expression in parentheses.

**`;` is retained**: it is an explicit separator used for multiple statements on one line (the same
model as Kotlin/Swift).

### Examples

```yaoxiang
// A newline terminates the statement (the vast majority of code)
a = 1
b = 2

// Continuation: binary operator at the end of the line
total = a +
    b + c

// Continuation: unclosed delimiters
t = (1,
     2)
io.println(
    "hi")

// Continuation: leading . (chained call)
result = list.map(x => x * 2)
    .filter(x => x > 10)
    .sum()

// Never merged: a leading ( starts an independent destructuring statement
x = f()
(c, d) = (3, 4)      // ✅ Destructuring, not f()(c, d)

// Never merged: a leading [ starts an independent list
x = 1
[1, 2, 3]            // ✅ Standalone expression statement

// Multiple statements on one line: semicolon
a = 1; b = 2
```

### Syntax Changes

The following is added after §2.9 in `syntax.md`:

```
StatementTerminator ::= ';' | Newline        （除非下列续行例外）
续行例外（换行不终止）：
  - '(' '[' '{' 深度 > 0
  - 行尾为二元运算符
  - 行首为 '.' 且上一行以 Identifier | ')' | ']' 结尾
永不合并：行首 '(' '[' 恒为新语句
```

| Before                                                          | After                                                                                                    |
| --------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------- |
| `Block ::= '{' Stmt* Expr? '}'` (no separator definition)       | `Block ::= '{' (Stmt StatementTerminator)* Expr? '}'`                                                    |
| Newlines have no defined role; leading `(` `[` `.` are absorbed | Newlines terminate statements; leading `(` `[` are never merged; leading `.` is an explicit continuation |
| `;` is optional but semantically ambiguous                      | `;` = explicit separator (multiple statements on one line); a newline may follow `;`                     |

## Detailed Design

### Statement Termination Decision (Parser Rule)

In the expression Pratt loop, before applying a postfix operator (`(` call, `[` index, `.` field
access), check:

```
continuation(prev_expr, op_token) =
    prev_expr 结束行 == op_token 起始行        // Same line: normal postfix
    || (op_token == '.' 且 prev_expr 以 Identifier/')'/']' 结束)  // Leading . chain
    || 括号深度 > 0                            // Inside unclosed delimiters
```

If the condition is not met → the expression ends and a new statement begins. Infix binary operators
do not participate in line checks (an operator at the end of a line = continuation, which is
naturally correct).

### Impact on the Grammar

- Add a line-number check to the postfix branch of `parse_expression` (Span already includes line
  numbers, so the lexer token stream does not need to change)
- Have statement parsing consume `;` and newline boundaries (preserving the semantics of
  `skip(Semicolon)`)
- A block's closing `}` and end-of-file EOF naturally terminate statements, so no additional
  handling is needed
- **Do not introduce a NEWLINE token** (Option B; see Alternatives)—Span line numbers are
  sufficient, minimizing the change

### Compiler Changes

| Component                                    | Change                                                                                                                                   |
| -------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/parser/parser_state.rs`   | Add a line check for postfix operators in `parse_expression`                                                                             |
| `src/frontend/core/parser/statements/*.rs`   | Minor adjustment to statement-boundary consumption logic                                                                                 |
| `docs/src/reference/language-spec/syntax.md` | Add a "Statement Termination Rules" subsection after §2.9                                                                                |
| Tests                                        | Add newline/continuation cases under `tests/yaoxiang/01-syntax/`; add regressions for leading-line absorption under `06-compile-errors/` |

### Backward Compatibility

- **The vast majority of existing code requires no changes**: lines beginning with an
  identifier/literal, wrapping after an operator at the end of a line, and newlines inside
  parentheses all behave as they do today
- **Points of behavioral change** (all in the direction of bug fixes):
  - Cross-line absorption of `f()(2)` / `1[99]` / `1.println()` changes from "silent/error" to "two
    separate statements"—the correct semantics
  - A leading `.` changes from "absorbed (error)" to "explicit chained continuation"—a new feature
- Risk: if valid code relies on "cross-line absorption" (for example, `f()\n(2)` is intended to call
  the returned function), it will become the two statements `f()` + `(2)`. Such code is already
  semantically incorrect or extremely rare, and needs to be confirmed during RFC review

## Trade-offs

### Advantages

- **Few rules and intuitive behavior**: two primary rules + three groups of exceptions, all based on
  practices validated by mainstream languages
- **Eliminate silent errors**: `f()(2)`, `1[99]`, and similar cases are no longer silently absorbed,
  and statement boundaries are predictable
- **Chain-call friendly**: leading `.` continuation aligns with Swift and industry-standard styles
- **No lexer changes**: the Span line-number approach is minimally invasive

### Drawbacks

- Leading binary-operator continuation (Scala 3 style) is not supported—wrapping requires
  parentheses, constraining a few styles
- Determining a leading `.` continuation relies on "the previous line ends with an
  identifier/`)`/`]`"; the rule must be documented

## Alternatives

| Option                                            | Description                                                                              | Why Not Selected                                                                                                                                |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| **A. Span line-number awareness (this proposal)** | The parser checks line numbers for postfix operators                                     | ✅ Adopted: minimal changes and clear rules                                                                                                     |
| **B. Go-style automatic semicolon insertion**     | A lexer nlsemi state machine that inserts `;` after specific tokens at the end of a line | Forces `{` to the end of a line and forbids leading `.`/operators, sacrificing chained-call style; incompatible with YaoXiang's free-form style |
| **C. Mandatory semicolons everywhere**            | Every statement must have `;`                                                            | Contradicts the existing ecosystem and current test files, where semicolons are optional                                                        |
| **D. Maintain the status quo**                    | No rules; token-driven                                                                   | The known defect persists, and statements silently disappear                                                                                    |

## Implementation Strategy

### Dependencies

- No external dependencies
- Orthogonal to RFC-010 (Unified Type Syntax): statement termination is a parser-layer rule and does
  not involve the type grammar

### Risks

- The boundary between a leading `.` chain and a "standalone statement beginning with `.`": `.foo()`
  cannot form a statement on its own (`.` is not a valid statement start), so continuation detection
  is unambiguous
- Existing tests that depend on absorption behavior must be reviewed individually (none are
  expected—every absorption case is a bug scenario)

## Open Questions

- [ ] Is leading binary-operator continuation (Scala 3 style) worth supporting? (@ChenXu233: leans
      toward not supporting it; parentheses are sufficient)
- [ ] Is a newline after `;` equivalent to an empty statement? In the existing parser, execution
      naturally continues after `skip(Semicolon)` followed by a newline, so no special handling is
      needed
- [ ] Should we introduce an "unused expression result warning" (Swift-style) as an additional
      safeguard against absorption? Discuss in a separate RFC

---

## Appendix A: Cross-Language Survey Comparison

| Language   | Approach                                                         | Leading `(`           | Chained `.`             | Leading Operator             | Assessment                                                   |
| ---------- | ---------------------------------------------------------------- | --------------------- | ----------------------- | ---------------------------- | ------------------------------------------------------------ |
| Go         | Lexer automatic semicolon insertion (2 rules)                    | ✅ Safe               | ❌ Forbidden            | ❌ Forbidden                 | Most deterministic, sacrificing chained style                |
| JavaScript | ASI 3 rules + restricted productions                             | ❌ **Famous pitfall** | Allowed                 | ⚠️ Pitfall                   | **Counterexample** (`a\n(b)` → call)                         |
| Python     | Hard NEWLINE boundary + implicit continuation inside parentheses | ✅ Safe               | ❌ Requires parentheses | ❌ Requires parentheses      | Most predictable, weakest continuation support               |
| Kotlin     | SEMI = semicolon or newline                                      | ✅ Safe               | ✅                      | ❌ (trailing-lambda pitfall) | Good, but the rules are deeply hidden                        |
| Swift      | Newline termination + whitespace rules                           | ✅ Safe               | ✅                      | ✅ Whitespace safeguard      | **Closest to this proposal**                                 |
| Scala 3    | nl token + regional rules + leading operators                    | ✅                    | ✅                      | ✅                           | Most complete, but also the most complex and over-engineered |

**This proposal = Go's determinism × Python's parenthesized continuation × Swift's leading `.`
chaining.** Swift is closest to the ideal; Scala 3 is the most complete, but its rules are too
heavy—being friendly to humans is not about having the most complete rule set, but about having
**few rules, each of which is intuitive**.

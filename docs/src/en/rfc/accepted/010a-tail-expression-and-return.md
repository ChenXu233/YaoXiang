---
title: 'RFC-010a: Tail Expression Evaluation and return Semantics'
status: 'Accepted'
author: 'Chenxu'
created: '2026-09-15'
updated: '2026-09-15'
group: 'rfc-010'
issue: '#342'
---

# RFC-010a: Tail Expression Evaluation and return Semantics

> **References**:
>
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — `name: type = value` model, `{}`
>   dependency-driven computation unit
> - [RFC-007: Function Definition Syntax Unification Plan](007-function-syntax-unification.md) —
>   code-block return rules, early return
> - [RFC-038: Statement Termination and Newline Rules](038-statement-termination.md) — newline
>   behavior for statements and expressions
> - [Language Specification §Type System](../../reference/language-spec/type-system.md) — the
>   `Never` explosion principle

## Summary

Unify the semantics of `return` and block evaluation, eliminating the conflict between RFC-007 and
RFC-010.

Propose **three self-consistent rules**: a block's value equals its tail expression (the sole exit
point); `return` is a **non-local exit** of type `Never` (it exits the function and does not “return
to the block”); an `if` without an `else` yields `Void`.

`return` and block evaluation are **not partitioned at the language level**—as a block,
`{ return n }` has the value `n` (type `Never`), while at the same time `return` exits the function.
The two coexist through the **explosion principle** (`Never <: T`). RFC-007's “early return” and
RFC-010's “blocks have values” are consequences of these three rules, rather than contradictory
special cases.

No new syntax and no new keywords.

## Implementation Status

This RFC has been accepted. The implementation status of the three rules is as follows:

| Rule                                   | Subitem                                                                                                   | Status                                                              |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| ① Block value = tail expression        | Function-body tail expression                                                                             | ✅ Implemented                                                      |
| ① Block value = tail expression        | Tail-position `if` / `match`                                                                              | ✅ Implemented (#344)                                               |
| ① Block value = tail expression        | Final assignment statement → `Void`                                                                       | ✅ Implemented                                                      |
| ① Block value = tail expression        | Empty block `{}` → `Void`                                                                                 | ✅ Implemented                                                      |
| ① Safeguards provided by type checking | Tail expression agrees with the declared return type                                                      | ✅ Implemented (#345)                                               |
| ② `return` is a non-local exit         | Exits through `if`/`while`/`for`/bare block/nested block                                                  | ✅ Implemented                                                      |
| ② `return` is a non-local exit         | Module initialization layer (Script top level) has no function boundary; rejected at compile time (E1109) | ✅ Implemented                                                      |
| ② `Never <: T` explosion principle     | `unify` and `is_subtype` are consistent                                                                   | ✅ Implemented (this correction resolves an internal inconsistency) |
| ③ `if` without `else` → `Void`         | Branch values do not leak in expression position                                                          | ✅ Implemented (#346)                                               |
| ① Block value = tail expression        | Bare block value binding `x = { ... }`                                                                    | ✅ Implemented (#343)                                               |
| ① Block value = tail expression        | `unsafe {}` value exit point                                                                              | ✅ Implemented (#347)                                               |
| ① Safeguards provided by type checking | Empty block / final-statement escape check                                                                | ✅ Implemented (#342, Open Question 5)                              |
| ① Block value = tail expression        | `spawn {}` value exit point (tail expression)                                                             | ✅ Implemented (#365)                                               |

Test corpus coverage: `tests/yaoxiang/03-semantics/rfc010a_block_value.yx` (positive) +
`tests/yaoxiang/06-compile-errors/tail_expr_type_mismatch{,_with_stmts}_err.yx` (negative) +
`tests/yaoxiang/06-compile-errors/top_level_return*_err.yx` (negative boundary cases for rule ②:
with a value / without a value / inside a value-binding block / inside an `if` block / inside an
`unsafe` block).

## Motivation

### Conflicting Descriptions

The Fibonacci example in the playground exposed a semantic discrepancy:

```yaoxiang
fib: (n: Int) -> Int = {
  if n <= 1 {
    return n          // Does this return belong to the "if" or to the function?
  }
  return fib(n - 1) + fib(n - 2)
}
```

Two accepted RFCs yield **opposite** conclusions:

| RFC                    | Description                                                                                                                            | Derived semantics                                                                 |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **RFC-007** (accepted) | Uses `factorial` as an example, with the heading **“Early Return: Using `return`”**: `if n <= 1 { return 1 }`                          | `return` exits both the `if` and the function body, **returning to the function** |
| **RFC-010** (accepted) | “`{}` is a dependency-driven computation unit…use `return` to explicitly return a value”; `spawn { return c }` returns the task result | `return` supplies a value to **this `{}`**                                        |

Under RFC-010, the braces in `if n <= 1 { return 1 }` form a computation unit, and `return 1` gives
it the value 1. The value of the `if` statement is therefore discarded, and the next line
necessarily executes—**fib recurses infinitely**. RFC-007 gives the correct behavior.

### Root Cause: `return` Has Two Roles

- **RFC-007 uses it to express “exit the function”**—a control-flow concept
- **RFC-010 uses it to express “this block's value is it”**—an evaluation concept

Using a control-flow keyword to express evaluation is a category error. When one word has two jobs,
every adjustment sacrifices one side.

### Downstream Documents Extend the Misinterpretation

`docs/src/reference/language-spec/syntax.md` extends RFC-010's notion of a “`{}` block” to **all
braces**:

- §2.9: “`return` in `{}` **always returns the contents to the enclosing scope**” (and calls this
  “unified semantics: all `{}` blocks”)
- §3.3: “`return` is used to **return a value from a code block**”

By contrast, RFC-010 originally defines **three kinds of value-bearing blocks** (`= {}` / `spawn {}`
/ `unsafe {}`) and **never mentions the braces of `if` / `while` / `for` / `match` anywhere**.

## Proposal

### Three Rules

```
① 块的值 = 尾表达式（唯一出口）
   赋值语句的值是 Void；空块 {} 的值是 Void
② return : (T) -> Never
   非局部退出：退出最近的函数边界
③ if 无 else → Void
```

**These three rules suffice to derive “early return”; no additional rule is needed to make `return`
specifically function-scoped.**

### Rule ①: The Value of a Block

The **last statement/expression** in a block is the block's value (the tail expression). This is
**not** “a block without a tail expression evaluates to `Void`”—a nonempty block always has a tail
expression (the final statement itself), while the empty block `{}` has the value `Void`.

```yaoxiang
// The tail expression determines the block's value
a = {
    x = compute()        // Assignment statement → Void
    x * 2                // Tail expression → the block's value
}

// Assignment used as the tail expression → the block's value is Void
b = {
    x = compute()
    log(x)               // Assignment statement → Void
}

// Write Void explicitly if you want Void
c = {
    log(x)
    Void                 // Explicit Void
}
```

**Design criterion (separation of mechanism and safeguards)**:

- **The language rule provides only the mechanism**: the final statement is the block value; the
  rule is singular and unambiguous
- **Safeguards are provided by type checking**: if a function is declared `-> Int` but its tail
  expression has an incompatible type → compile error
- **The language does not prevent “mistakes in intent”**: if the tail expression's type happens to
  match the return type but its semantics are not intended, that is an authoring oversight that the
  language cannot detect. **Intent errors are not prevented by language rules.**
- **To avoid returning a value, explicitly write `Void`**

This replaces RFC-010's requirement that “`= { ... }` must use `return`, otherwise it returns
`Void`,” as well as its rationale that “an explicit `return` is needed to eliminate the ambiguity of
whether the final expression is the return value.”

### Rule ②: `return` Is a Non-Local Exit

The type of `return` is `Never` (zero constructors; no value inhabits it). Its semantics are:

- **Exit the nearest function boundary**, passing the value to the caller
- **Pass through every block**—any `if` / `while` / `for` / `match` / bare block / `spawn` /
  `unsafe` that is present

**What constitutes a function boundary (the prerequisite for rule ②)**: a named function body, a
lambda body, and a `spawn` body each constitute a function boundary, and `return` exits the nearest
one. **The module initialization layer does not constitute a function boundary**—the top-level
statement sequence of a Script (a single file without `yaoxiang.toml`, SPEC syntax §3.11) has no
“nearest function boundary” to exit, so `return` is **rejected at compile time** (`E1109`): allowing
it would merely silently terminate initialization at runtime and skip the remaining top-level
statements. A block value is not a function boundary either, and `return` inside a top-level
value-binding block is likewise rejected.

`return` does not “return to the block.” As a block, `{ return n }` has the value `n` (by the
tail-expression rule), with **type `Never`**; at the same time, `return` exits the function. **Both
facts hold simultaneously.**

### Rule ③: `if` Without `else`

```yaoxiang
x = if c { 19 }        // no else
```

When the condition is false, there is no branch to evaluate, so it takes `Void`. Therefore, the
value type of this `if` is `Void` (or it cannot be used in a non-`Void` position).

When a value is needed, explicitly provide both branches:

```yaoxiang
x = if c { 19 } else { 20 }
```

### `Never` Is the Technical Foundation for Coexistence

`Never <: T` holds for every type `T` (the explosion principle; see the Language Specification §Type
System). Therefore:

```yaoxiang
fib: (n: Int) -> Int = {
  if n <= 1 {
    return n              // Tail expression: Never
  }                       // → the value of this if: Never
  fib(n - 1) + fib(n - 2) // → the block's value: Int
}
```

- The value of the branch body `{ return n }` is `Never`
- The `if` has a single branch of type `Never` ⇒ the value of the `if` is `Never`
- A `Never`-typed statement means that **the sequence terminates here**—the following statement is
  not “the next one to execute sequentially”
- And `Never` can be reduced to any type (the explosion principle), so the entire block satisfies
  `-> Int`

**“Early return” therefore follows naturally**: `Never` terminates the sequence, and the explosion
principle permits reduction.

## Detailed Design

### Formalization of Blocks and Tail Expressions

```
Block        ::= '{' Stmt* '}'                     // Empty block → Void
               | '{' Stmt* Expr '}'                // Value = Expr
Expr         ::= ...
               | Return                            // Type Never
Stmt         ::= Assignment | ExprStmt | ...

值(Block)：
  空块                    → Void
  { ...; e }              → 类型(e)
  { ...; s }（s 为语句）  → Void          // The value of an assignment is Void
```

### Type Rules for `return`

```
return e : Never        where e : T

// Because Never <: T' holds for any T', return can appear in a position of any return type
```

**No additional rule is needed to constrain the validity of `return`**—the explosion principle
already covers it. This makes questions such as “Can `return` appear in a function returning `X`?”
disappear.

### Multi-Branch Merging

```
join(A, B)：
  若 A : Never  → B
  若 B : Never  → A
  否则          → 要求 A、B 兼容（同一类型或可达共同上界）
```

The multiple branches of an `if` / `match` are merged according to `join`. A branch containing
`return` has type `Never` and does not participate in the merge.

### Consistency with RFC-007

RFC-007's examples **fully comply with this RFC** and require no revision:

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 { return 1 }          // Never branch, ignored by join
    return n * factorial(n - 1)     // Function exit
}
```

“Early return” is not a special case, but a **consequence** of rules ①② and the explosion principle.

### Unified Perspective (Design Principle)

The braces of `if` / `while` are **both imperative control bodies and declarative evaluation
units**—this is a **difference in perspective, not two kinds of language construct**. Therefore:

- **Do not partition at the language level** between “control-flow bodies” and “evaluation units”
- All blocks share the same evaluation rules (rule ①)
- `return` is the only exceptional mechanism, and its exceptional nature comes from the
  type-theoretic properties of `Never`, not from a syntactic special case

This allows declarative and Python-style syntax to coexist naturally:

```yaoxiang
a = if input > 10 { 19 } else { 20 }
b = { x = f(); x * 2 }
c = spawn { fetch("a") }
```

## Trade-offs

### Advantages

- **Eliminates the RFC conflict**: RFC-007 and RFC-010 shift from contradiction to a relationship of
  implication, with neither side sacrificed
- **Minimal number of rules**: three rules plus one type-theoretic property (the explosion
  principle), with no special cases
- **Unambiguous meaning of `return`**: exit the function. There is no longer a need to determine
  whether it belongs to the block value or the function value
- **Unified perspective**: imperative and declarative styles coexist without partitioning them at
  the language level
- **Consistent with mature languages**: Rust likewise coexists “tail expressions + `return : !`”
- **Zero new syntax**: no keywords are added, and the parser's syntactic rules are unchanged

### Disadvantages

- **Risk of accidental returns from the final expression**: forgetting to remove the final line
  silently changes the returned value
  - Mitigation: type checking rejects incompatible types; the language does not promise to prevent
    mistakes in intent (see the design criterion)
- **Downstream documents require synchronized revisions**: examples in accepted documents must be
  rewritten
- **The interaction with statement termination must be made explicit**: whether a newline-terminated
  final expression still serves as the block value (see the open question)

## Alternatives

### Option A: `return` Retains Both Roles and Dispatches According to the Containing Block's Type

In a function body `= {}`, `return` belongs to the function; in `spawn {}` / `unsafe {}`, it belongs
to the block; in an `if {}` / bare block, it belongs to whom?

**Reason for rejection**: the ownership of `if` cannot be adjudicated—this is precisely the original
conflict. Users would also have to memorize which blocks belong to whom, with no principled basis
(why should `if` belong to the function while a bare block belongs to itself?).

### Option B: Strict Block Return (`return` Always Belongs to the Current Block)

**Reason for rejection**: **this is a functional deficiency**. `return` can never exit a function
early from a nested block, making guard clauses (`if err { return }`) impossible to write. Functions
could only be written as deeply nested expressions.

### Option C: Use a New Keyword for the Block's Value (`give x` / `yield x`)

**Reason for rejection**: this violates RFC-036's **zero-syntax-change** principle (a new keyword
must be added), and users have to learn two concepts (`return` exits, while `give` evaluates). The
tail-expression approach introduces no new concept.

### Option D: Keep RFC-010 Unchanged (`return` Must Be Explicit)

**Reason for rejection**: the conflict with RFC-007 cannot be reconciled (see Motivation). Moreover,
the implementation as tested has already taken the tail-expression path.

## Appendix B: Design Decision Record

| Aspect                               | Decision                                                                                     | Rationale                                                                      |
| ------------------------------------ | -------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------ |
| `return` semantics                   | Function exit, type `Never`; does not return to the block                                    | Eliminates the category error of one word serving two roles                    |
| Block value exit point               | Tail expression (sole exit point)                                                            | Minimal number of rules; consistent with Rust                                  |
| No tail expression                   | Does not exist (a nonempty block always has a tail expression; an empty block `{}` → `Void`) | Write `Void` explicitly to obtain `Void`                                       |
| Assignment value                     | `Void`                                                                                       | An assignment is a statement, not a value producer                             |
| `if` without an `else`               | `Void`                                                                                       | There is no branch to evaluate when the condition is false                     |
| Division of mechanism and safeguards | The language provides the mechanism; type checking provides the safeguards                   | The language does not promise to prevent “mistakes in intent”                  |
| Control-flow body / evaluation unit  | Do not partition them at the language level; treat the difference as one of perspective      | Imperative and declarative styles coexist, avoiding unprincipled special cases |
| Handling erroneous examples          | Delete them directly; do not retain erroneous code                                           | Retaining seemingly usable but incorrect code is misleading                    |

## Appendix C: Glossary

| Term                | Definition                                                                                                        |
| ------------------- | ----------------------------------------------------------------------------------------------------------------- |
| Tail expression     | The last value-producing expression in a block; the block's value is that expression                              |
| Non-local exit      | A control-flow transfer that crosses an outer evaluation unit and acts directly on a function boundary (`return`) |
| Explosion principle | `Never <: T` holds for any `T`, allowing `Never` to be reduced to any type                                        |
| Value-bearing block | `= {}` / `spawn {}` / `unsafe {}`—the value exit point is the tail expression                                     |
| join                | The multi-branch merge rule; `Never` branches do not participate in the merge                                     |

## Appendix D: Adjudicating Function / Block Value Ambiguity

### Ruling: The Content Determines the Type

The same principle should apply consistently to dictionaries and blocks:

| Case                          | Result                        | Basis                                        |
| ----------------------------- | ----------------------------- | -------------------------------------------- |
| `value` is a `Lambda` (`=>`)  | Function                      | `=>` is an explicit function constructor     |
| Annotation is `Fn`            | Function                      | A function type is declared                  |
| Annotation is a non-`Fn` type | Block value                   | The annotation is the type (`x: Int = {..}`) |
| **No annotation**             | **Inferred from the content** | **The type is determined by the content**    |

```yaoxiang
x: Int = { y = 5; y }      // Block value: x = 5 (annotation is not Fn)
f: () -> Int = { 5 }       // Function: f() = 5 (annotation is Fn)
f = { 5 }                  // Value: f = 5 (no annotation → inferred from content)
f = {}                     // Value: f = Void (empty block)
b = () => 5                // Function: explicit lambda
d = { "a": 1 }             // Value: Dict (content is self-describing)
```

**The type is determined by the content**, regardless of whether an annotation is present. An
annotation still declares the type (`f: () -> Int`), but its absence does not impose a default type.

### Placement of `{}`

The `Dict` grammar requires at least one key. Since `{}` has no content on which to base a decision,
it takes the zero form of the block structure → an empty block with the value `Void`. Use
`dict.new()` for an empty dictionary. See spec [§2.9.1](../../reference/language-spec/syntax.md).

## References

- [RFC-007: Function Definition Syntax Unification Plan](007-function-syntax-unification.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-038: Statement Termination and Newline Rules](038-statement-termination.md)
- [RFC-030: assert Assertion Mechanism](030-assert-mechanism.md) — refined-type application of
  `Never`
- [Language Specification §Type System](../../reference/language-spec/type-system.md) — the ⊥ / ⊤
  roles of `Never` / `Void`
- [Rust Reference: `!` never type](https://doc.rust-lang.org/reference/types/never.html) — an
  isomorphic application of the explosion principle

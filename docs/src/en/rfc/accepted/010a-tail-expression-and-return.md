---
title: 'RFC-010a: Tail Expression Evaluation and return Semantics'
status: 'Accepted'
author: '晨煦'
created: '2026-09-15'
updated: '2026-09-15'
group: 'rfc-010'
issue: '#342'
---

# RFC-010a: Tail Expression Evaluation and return Semantics

> **Reference**:
>
> - [RFC-010: Unified Type Syntax](010-unified-type-syntax.md) — `name: type = value` model, `{}`
>   dependency-driven computation unit
> - [RFC-007: Unified Function Definition Syntax](007-function-syntax-unification.md) — code-block
>   return rules, early return
> - [RFC-038: Statement Termination and Newline Rules](038-statement-termination.md) — newline
>   behavior of statements and expressions
> - [Language Specification §Type System](../../reference/language-spec/type-system.md) — `Never`
>   explosion principle

## Summary

Unify the semantics of `return` and block evaluation, eliminating the conflict between RFC-007 and
RFC-010.

Propose **three self-consistent rules**: a block's value equals its tail expression (its sole exit);
`return` is a **non-local exit** of type `Never` (it exits the function rather than “returning to
the block”); and an `if` without an `else` evaluates to `Void`.

`return` and block evaluation are **not divided at the language level**—as a block, `{ return n }`
has the value `n` (of type `Never`), while the effect of `return` is to exit the function. Both
facts coexist through the **explosion principle** (`Never <: T`). RFC-007's “early return” and
RFC-010's “blocks have values” are corollaries of these three rules, rather than contradictory
special cases.

No new syntax and no new keywords.

## Implementation Status

This RFC has been accepted. The implementation status of the three rules is as follows:

| Rule                                   | Subitem                                                                                                             | Status                                                              |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| ① Block value = tail expression        | Function-body tail expression                                                                                       | ✅ Implemented                                                      |
| ① Block value = tail expression        | Tail-position `if` / `match`                                                                                        | ✅ Implemented (#344)                                               |
| ① Block value = tail expression        | Trailing assignment statement → `Void`                                                                              | ✅ Implemented                                                      |
| ① Block value = tail expression        | Empty block `{}` → `Void`                                                                                           | ✅ Implemented                                                      |
| ① Protection provided by type checking | Reconciliation of the tail expression and declared return type                                                      | ✅ Implemented (#345)                                               |
| ② `return` is a non-local exit         | Exits `if`/`while`/`for`/bare blocks/nested blocks                                                                  | ✅ Implemented                                                      |
| ② `return` is a non-local exit         | The module initialization layer (Script top level) has no function boundary and is rejected at compile time (E1109) | ✅ Implemented                                                      |
| ② `Never <: T` explosion principle     | `unify` and `is_subtype` are consistent                                                                             | ✅ Implemented (this correction resolves an internal contradiction) |
| ③ `if` without `else` → `Void`         | Branch values do not leak into expression position                                                                  | ✅ Implemented (#346)                                               |
| ① Block value = tail expression        | Bare block-value binding `x = { ... }`                                                                              | ✅ Implemented (#343)                                               |
| ① Block value = tail expression        | `unsafe {}` value exit                                                                                              | ✅ Implemented (#347)                                               |
| ① Protection provided by type checking | Escape validation for empty blocks / trailing statements                                                            | ✅ Implemented (#342 open question 5)                               |
| ① Block value = tail expression        | `spawn {}` value exit (tail expression)                                                                             | ✅ Implemented (#365)                                               |

Test corpus coverage: `tests/yaoxiang/03-semantics/rfc010a_block_value.yx` (positive) +
`tests/yaoxiang/06-compile-errors/tail_expr_type_mismatch{,_with_stmts}_err.yx` (negative) +
`tests/yaoxiang/06-compile-errors/top_level_return*_err.yx` (negative boundary cases for Rule ②:
with a value/without a value/inside a top-level value-binding block/inside an `if` block/inside an
`unsafe` block).

## Motivation

### Conflicting Interpretations

The Fibonacci example in the playground exposes a semantic divergence:

```yaoxiang
fib: (n: Int) -> Int = {
  if n <= 1 {
    return n          // Does this `return` belong to the `if` or to the function?
  }
  return fib(n - 1) + fib(n - 2)
}
```

Two accepted RFCs lead to **opposite** conclusions:

| RFC                    | Description                                                                                                                            | Derived semantics                                                                 |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------- |
| **RFC-007** (accepted) | Using `factorial` as an example, the title reads **“Early return: using `return`”**: `if n <= 1 { return 1 }`                          | `return` exits both the `if` and the function body, **returning to the function** |
| **RFC-010** (accepted) | “`{}` is a dependency-driven computation unit…use `return` to explicitly return a value”; `spawn { return c }` returns the task result | `return` supplies **this `{}`** with a value                                      |

Under RFC-010, the braces of `if n <= 1 { return 1 }` form a computation unit, and `return 1` gives
it the value 1. The value of the `if` statement is therefore discarded and the next line necessarily
executes—making `fib` recurse infinitely. RFC-007 gives the correct result.

### Root Cause: `return` Has Two Roles

- **RFC-007 uses it to mean “exit the function”**—a control-flow concept
- **RFC-010 uses it to mean “this block's value is it”**—an evaluation concept

Using a control-flow keyword to express evaluation is a category error. When one word serves two
roles, any adjustment sacrifices one side.

### Downstream Documents Erroneously Broaden the Interpretation

`docs/src/reference/language-spec/syntax.md` extends RFC-010's “`{}` block” to **all braces**:

- §2.9: “`return` within `{}` **always returns the contents to the enclosing scope**” (also
  described as “unified semantics: all `{}` blocks”)
- §3.3: “`return` is used to **return a value from a code block**”

RFC-010 itself defines **three kinds of value-bearing blocks** (`= {}` / `spawn {}` / `unsafe {}`)
and **does not mention the braces of `if` / `while` / `for` / `match` anywhere**.

## Proposal

### The Three Rules

```
① 块的值 = 尾表达式（唯一出口）
   赋值语句的值是 Void；空块 {} 的值是 Void
② return : (T) -> Never
   非局部退出：退出最近的函数边界
③ if 无 else → Void
```

**These three rules are sufficient to derive “early return”; no additional rule is needed to make
`return` specifically refer to a function.**

### Rule ①: The Value of a Block

The **last statement/expression** in a block is the block's value (the tail expression). This is
**not** “`Void` when there is no tail expression”—a non-empty block always has a tail expression
(the final statement itself), while the value of an empty block `{}` is `Void`.

```yaoxiang
// The tail expression determines the block's value
a = {
    x = compute()        // Assignment statement → Void
    x * 2                // Tail expression → the block's value
}

// Assignment as the tail expression → the block's value is Void
b = {
    x = compute()
    log(x)               // Assignment statement → Void
}

// Write Void explicitly for a Void value
c = {
    log(x)
    Void                 // Explicit Void
}
```

**Design criteria (separation of mechanism and protection)**:

- **The language rule provides only the mechanism**: the final statement is the block value; the
  rule is singular and unambiguous
- **Protection is provided by type checking**: if a function declares `-> Int` but the tail
  expression's type does not match → compile-time error
- **The language does not prevent “mistaken intent”**: if the tail expression's type happens to
  match the return type but its semantics are not intended, that is an authorial oversight that the
  language cannot detect. **Do not rely on language rules to prevent mistaken intent.**
- **If you do not want to return a value, explicitly write `Void`**

This replaces RFC-010's rule that “`= { ... }` must use `return`, otherwise it returns `Void`”, as
well as its rationale that “an explicit `return` is needed to eliminate the ambiguity of whether the
final expression is the return value”.

### Rule ②: `return` Is a Non-Local Exit

The type of `return` is `Never` (zero constructors, so no value can inhabit it). Its semantics are:

- **Exit the nearest function boundary**, handing the value to the caller
- **Pass through every block**—including, where present, `if` / `while` / `for` / `match` / bare
  blocks / `spawn` / `unsafe`

**What constitutes a function boundary (the precondition for Rule ②)**: named function bodies,
lambda bodies, and `spawn` bodies each constitute a function boundary, and `return` exits the
nearest one. **The module initialization layer does not constitute a function boundary**—the
sequence of top-level statements at the Script top level (a single file without `yaoxiang.toml`,
SPEC syntax §3.11) has no “nearest function boundary” to exit, so `return` is **rejected at compile
time** (`E1109`): allowing it would only silently terminate initialization at runtime and skip the
remaining top-level statements. A block value is not a function boundary, and a `return` inside a
top-level value-binding block is likewise rejected.

`return` does not “return to the block”. As a block, `{ return n }` has the value `n` (by the
tail-expression rule), **of type `Never`**; at the same time, the effect of `return` is to exit the
function. **Both facts hold simultaneously.**

### Rule ③: `if` Without `else`

```yaoxiang
x = if c { 19 }        // No else
```

When the condition is false, there is no branch to evaluate, so the result is `Void`. The value type
of this `if` is therefore `Void` (or it cannot be used in a non-`Void` position).

When a value is needed, explicitly provide both branches:

```yaoxiang
x = if c { 19 } else { 20 }
```

### `Never` Is the Technical Basis for Their Coexistence

`Never <: T` holds for every type `T` (the explosion principle; see the Language Specification §Type
System). Therefore:

```yaoxiang
fib: (n: Int) -> Int = {
  if n <= 1 {
    return n              // Tail expression: Never
  }                       // → Value of this if: Never
  fib(n - 1) + fib(n - 2) // → Block value: Int
}
```

- The branch body `{ return n }` has the value `Never`
- This `if` has only one branch, and it is `Never` ⇒ the value of the `if` is `Never`
- A statement of type `Never` means that **the sequence terminates here**—the following statement is
  not “the next statement to execute sequentially”
- `Never` can be reduced to any type (the explosion principle), so the entire block satisfies
  `-> Int`

**“Early return” therefore follows naturally**: a `Never` aborts the sequence, and the explosion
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
  { ...; s }（s 为语句）  → Void          // 赋值的值是 Void
```

### Typing Rules for `return`

```
return e : Never        where e : T

// Because Never <: T' holds for every T', return may appear in any return-type position
```

**No additional rule is needed to constrain the validity of `return`**—the explosion principle
already covers it. This makes questions such as “can `return` appear in a function that returns
`X`?” disappear.

### Multi-Branch Merging

```
join(A, B)：
  若 A : Never  → B
  若 B : Never  → A
  否则          → 要求 A、B 兼容（同一类型或可达共同上界）
```

The multiple branches of `if` / `match` are merged according to `join`. Branches containing `return`
do not participate in the merge because their type is `Never`.

### Consistency with RFC-007

The examples in RFC-007 **fully conform to this RFC** and require no revision:

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 { return 1 }          // Never branch, ignored by join
    return n * factorial(n - 1)     // Function exit
}
```

“Early return” is not a special case; it is a **corollary** of Rules ① and ② and the explosion
principle.

### Differences from RFC-010 and Revision Requirements

RFC-010's definitions have been revised in accordance with this RFC. The differences are as follows:

| Original RFC-010 clause                                                            | Current definition                                                                               |
| ---------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------ |
| “`= { ... }` must use `return`, otherwise it returns `Void`”                       | Block value = tail expression; empty block → `Void`                                              |
| Rationale: “an explicit `return` is needed to eliminate tail-expression ambiguity” | Does not hold—tail expressions introduce no ambiguity, and `return` does not interfere with them |
| Three examples using `return c` / `return SqliteDb`                                | Tail-expression form (unified value exit for `spawn` / `unsafe`)                                 |

**RFC-010's core design** (`{}` as a dependency-driven computation unit) **remains unchanged**; only
the value exit changes from `return` to a tail expression.

### Unifying the Perspective (Design Principle)

The braces of `if` / `while` are **both imperative control bodies and declarative evaluation
units**—this is a **difference in perspective, not two language constructs**. Therefore:

- **Do not divide at the language level** between “control-flow units” and “evaluation units”
- All blocks share the same set of evaluation rules (Rule ①)
- `return` is the sole exception mechanism, and its exceptional nature derives from the
  type-theoretic property of `Never`, not from a syntactic special case

This allows declarative and Python-style code to coexist naturally:

```yaoxiang
a = if input > 10 { 19 } else { 20 }
b = { x = f(); x * 2 }
c = spawn { fetch("a") }
```

## Trade-offs

### Advantages

- **Eliminate the RFC conflict**: RFC-007 and RFC-010 move from a contradiction to a corollary
  relationship, without sacrificing either side
- **Minimal number of rules**: three rules plus one type-theoretic property (the explosion
  principle), with no special cases
- **Unambiguous meaning of `return`**: exit the function. There is no longer any need to decide
  whether it belongs to the “block value / function value”
- **Unified perspective**: imperative and declarative styles coexist without being divided at the
  language level
- **Consistent with mature languages**: Rust likewise coexists via “tail expression + `return : !`”
- **Zero new syntax**: no keywords are added, and no parser grammar rules are changed

### Disadvantages

- **Risk of accidental returns when the final expression is treated as the value**: if the final
  line is accidentally left in place, the return value changes silently
  - Mitigation: type checking rejects mismatches; the language does not promise protection against
    mistaken intent (see the design criteria)
- **Downstream documents require synchronized revisions**: examples in accepted documents must be
  rewritten
- **The interaction with statement termination must be made explicit**: whether a newline-terminated
  final expression remains the block value (see the open questions)

## Alternatives

### Alternative A: `return` Retains Both Roles and Is Dispatched by the Enclosing Block's Type

In a function body `= {}`, `return` belongs to the function; in `spawn {}` / `unsafe {}`, it belongs
to the block; in `if {}` / a bare block, it belongs to whom?

**Reason for rejection**: ownership by `if` cannot be adjudicated—this is precisely the original
conflict. Users would also have to remember “which blocks own it”, with no principled basis (why
should `if` belong to the function while a bare block belongs to itself?).

### Alternative B: Strict Block Return (`return` Always Belongs to the Current Block)

**Reason for rejection**: **missing functionality**. `return` can never exit a nested block early to
return from a function, making a guard clause (`if err { return }`) impossible to write. Functions
could only be written as deeply nested expressions.

### Alternative C: Use a New Keyword for the Block Value (`give x` / `yield x`)

**Reason for rejection**: this violates RFC-036's **zero-syntax-change principle** (a new keyword
must be added), and users must learn two concepts (`return` exits and `give` evaluates). The
tail-expression approach introduces no new concepts.

### Alternative D: Keep RFC-010 Unchanged (`return` Must Be Explicit)

**Reason for rejection**: its conflict with RFC-007 cannot be reconciled (see Motivation). Moreover,
the implementation has already empirically taken the tail-expression path.

## Revisions to Downstream Documents

The semantics defined in this RFC have become authoritative for downstream documents. All relevant
documents have been synchronized, and no deprecated wording is retained.

## Open Questions

- [x] Interaction between tail expressions and RFC-038's statement-termination rules: Is a
      newline-terminated final expression still the block value? (@晨煦: this must be confirmed
      together with RFC-038 rules such as “a line-leading `(`/`[` never merges”)—empirically
      verified: a newline-terminated final expression (including one beginning with `(` / `[` / a
      list literal) is a block value in every case
- [x] When `name = { ... }` is a function and when it is a block-value binding—see Appendix D (the
      content determines the type)
- [x] The concrete forms after rewriting `unsafe {}` / `spawn {}`—both tail expressions have been
      empirically verified to work
- [x] Interaction between the `join` of `match` branches and exhaustiveness checking (depends on
      RFC-010b)—empirically verified: `Never` branches do not participate in the merge, and the
      `join` behavior of multi-branch `if` / `match` is correct
- [x] Diagnostic wording when an empty block `{}` is a function body whose return type is not
      `Void`—reuse the existing `E1012`, with the location pointing to the annotation

---

## Appendix A: Empirical Evidence

The following cases were all reproduced on 0.8.0.

| Code                                              | Observed                            |
| ------------------------------------------------- | ----------------------------------- |
| `h: (n)->Int = { if n==0 { return 7 } return 8 }` | `h(0)=7`, `h(1)=8`                  |
| `f: (n)->Int = { n + 1 }`                         | `5` (the tail expression is usable) |
| `f: ()->Int = { if c {5} else {6} }`              | `void` (should be `5`, see #344)    |
| `f: ()->Int = if c {5} else {6}`                  | `5`                                 |
| `f: ()->Int = { match ... }`                      | Correct                             |
| `f: ()->Int = { while ...; i }`                   | Correct                             |
| `{ y = 5; y }` as a binding expression            | `E3006` (see #343)                  |
| `f: ()->Int = { "s" }`                            | Passes silently (see #345)          |
| `x = if c { 19 }` (without `else`)                | `19` (should be `Void`, see #346)   |
| `v = unsafe { 42 }`                               | `void` (see #347)                   |
| `y = if c { 111 } else { 222 }`                   | `111`                               |
| `while { if i==2 { return 42 } }`                 | `42` (escapes the loop)             |
| Nested `{ { return 5 } return 1 }`                | `5` (escapes the bare block)        |

## Appendix B: Design Decision Record

| Decision                             | Resolution                                                                                 | Rationale                                                                      |
| ------------------------------------ | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------ |
| Semantics of `return`                | Function exit, type `Never`; does not return to the block                                  | Eliminates the category error of one word having two roles                     |
| Block value exit                     | Tail expression (sole exit)                                                                | Minimal number of rules; consistent with Rust                                  |
| No tail expression                   | Does not exist (a non-empty block always has a tail expression; empty block `{}` → `Void`) | Write `Void` explicitly when `Void` is desired                                 |
| Value of an assignment               | `Void`                                                                                     | An assignment is a statement, not a value producer                             |
| `if` without `else`                  | `Void`                                                                                     | No branch can be evaluated when the condition is false                         |
| Division of mechanism and protection | The language provides the mechanism; type checking provides protection                     | The language does not promise protection against “mistaken intent”             |
| Control-flow unit / evaluation unit  | No division at the language level; treated as a difference in perspective                  | Imperative and declarative styles coexist, avoiding unprincipled special cases |
| Handling erroneous examples          | Delete them directly; do not retain erroneous code                                         | Retaining seemingly usable erroneous code is misleading                        |

## Appendix C: Glossary

| Term                | Definition                                                                                                      |
| ------------------- | --------------------------------------------------------------------------------------------------------------- |
| Tail expression     | The last value-producing expression in a block; the block's value is that expression                            |
| Non-local exit      | A control-flow transfer that crosses outer evaluation units and acts directly on a function boundary (`return`) |
| Explosion principle | `Never <: T` holds for every `T`, allowing `Never` to be reduced to any type                                    |
| Value-bearing block | `= {}` / `spawn {}` / `unsafe {}`—the value exit is the tail expression                                         |
| join                | The multi-branch merging rule; `Never` branches do not participate in the merge                                 |

## Appendix D: Ruling on the Function/Block-Value Ambiguity

### The Question

Two accepted RFCs have defined `name = { ... }` as different things: RFC-007 (function syntax)
treats it as a function (the “zero-argument minimal form” `name = { return ... }`), while RFC-010 /
010a treats it as a block value (`= {}` is a value-bearing block whose value is the tail
expression). The same syntactic position has two sets of semantics, causing the implementation to
register the block as a zero-argument function in `callable_parts()`, while `generate_block_ir`
instead extracts it as a block value—the two layers are inconsistent.

### Ruling: The Content Determines the Type

The same principle should apply consistently to dictionaries and blocks:

| Case                              | Result                    | Basis                                        |
| --------------------------------- | ------------------------- | -------------------------------------------- |
| `value` is a `Lambda` (`=>`)      | Function                  | `=>` is an explicit function constructor     |
| The annotation is `Fn`            | Function                  | A function type is declared                  |
| The annotation is a non-`Fn` type | Block value               | The annotation is the type (`x: Int = {..}`) |
| **No annotation**                 | **Inferred from content** | **The content determines the type**          |

```yaoxiang
x: Int = { y = 5; y }      // Block value: x = 5 (non-Fn annotation)
f: () -> Int = { 5 }       // Function: f() = 5 (Fn annotation)
f = { 5 }                  // Value: f = 5 (no annotation → inferred from content)
f = {}                     // Value: f = Void (empty block)
b = () => 5                // Function: explicit lambda
d = { "a": 1 }             // Value: Dict (self-describing content)
```

**Why not “default to a function when there is no annotation”**: that would make `f = { 5 }` a
function while `d = { "a": 1 }` is a dictionary—the same `{` in the same unannotated position would
yield things from different categories. None of the three reasons once considered holds:

1. Zero changes to existing code—the migration cost is payable (211 files, 704 occurrences), and is
   not a semantic basis
2. Function definitions are common, while block values are uncommon—frequency is not a type rule
3. RFC-007 has been accepted, so changing it is more expensive than changing this RFC—changing the
   wrong thing does not make it right merely because it is expensive

**The type is determined by the content**, regardless of whether an annotation is present. The
annotation still declares the type (`f: () -> Int`), but the absence of an annotation does not
impose a default.

### Placement of `{}`

The `Dict` grammar requires at least one key. Since `{}` has no content on which to base an
inference, it takes the zero form of the block structure → an empty block, with the value `Void`.
Use `dict.new()` for an empty dictionary. See the specification
[§2.9.1](../../reference/language-spec/syntax.md).

### Accompanying Implementation Corrections

1. **Annotations must not determine value extraction**: `generate_function_ir` and two other
   locations previously used `return_type != Void` as the threshold for extracting the tail
   expression, causing the tail expression of an unannotated `f = { 5 }` to be silently discarded
   and `Void` to be returned. The annotation determines only whether to _check_, not whether to
   _evaluate_.
2. **`callable_parts()` no longer unconditionally consumes blocks**: dispatch is now uniformly
   determined by `Expr::block_binding_is_function(annotation, value)`.

## References

- [RFC-007: Unified Function Definition Syntax](007-function-syntax-unification.md)
- [RFC-010: Unified Type Syntax](010-unified-type-syntax.md)
- [RFC-038: Statement Termination and Newline Rules](038-statement-termination.md)
- [RFC-030: assert Assertion Mechanism](030-assert-mechanism.md) — application of refined types to
  `Never`
- [Language Specification §Type System](../../reference/language-spec/type-system.md) — the ⊥ / ⊤
  positioning of `Never` / `Void`
- [Rust Reference: `!` never type](https://doc.rust-lang.org/reference/types/never.html) — an
  isomorphic application of the explosion principle

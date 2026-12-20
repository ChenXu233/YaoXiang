# Syntax Specification

This document defines the syntax specification of the YaoXiang programming language, including
lexical structure, grammar rules, and operator precedence.

---

## Chapter 1: Lexical Structure

### 1.1 Source Files

YaoXiang source files must use UTF-8 encoding. Source files generally use the `.yx` extension.

### 1.2 Classification of Lexical Units

| Category   | Description                                | Examples                  |
| ---------- | ------------------------------------------ | ------------------------- |
| Identifier | Starts with a letter or underscore         | `x`, `_private`, `my_var` |
| Keyword    | A reserved word predefined by the language | `use`, `mut`, `and`       |
| Literal    | A fixed value                              | `42`, `"hello"`, `true`   |
| Operator   | An operator symbol                         | `+`, `-`, `*`, `/`        |
| Separator  | A syntactic separator                      | `(`, `)`, `{`, `}`, `,`   |

### 1.3 Keywords

YaoXiang has **17 keywords** (`keyword_from_str` in `src/frontend/core/lexer/state.rs`, each
corresponding to one `TokenKind`):

```
use     spawn   ref     mut
if      else    match   while   for
in      return  break   continue
as      unsafe  and     or
```

`and` / `or` are the **keywords** for logical AND / OR (Zig-style; `and` has higher precedence than
`or`, see levels 10–11 in §2.2); unary negation uses the symbol `!` and is orthogonal to them.

These keywords have special meanings in every context and cannot be used as identifiers.

> **`type` is no longer a keyword** (RFC-010): write type definitions using the
> `Name: Type = { ... }` notation. Both `keyword_from_str` and the `TokenKind` enum header
> (`src/frontend/core/lexer/tokens.rs`) are marked with “RFC-010: 'type' keyword removed”.
>
> **`pub` is no longer a keyword** (RFC-029g, accepted on 2026-10-02): the language has no
> visibility mechanism; `pub` has been removed wholesale from the lexer, AST, type checker,
> dead-code exemptions, formatter, and LSP
> ([RFC-029g](../../rfc/accepted/029g-remove-pub-and-auto-bind.md)). It is now merely an ordinary
> identifier—the old form `pub x = 1` reports E1001 as an undefined name. All top-level bindings are
> importable by default, and modifiers make no difference to visibility
> ([RFC-029](../../rfc/accepted/029-module-semantics.md)).

### 1.4 Reserved Words

YaoXiang's “reserved words” are divided into three layers, recognized by the parser and type checker
at different stages:

#### 1.4.1 Literal Reserved Words

The parser has dedicated tokens for literal identifiers, which cannot be used as ordinary
identifiers:

| Identifier | Owning Type | Description                                                                                                   |
| ---------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `true`     | Bool        | Boolean true value                                                                                            |
| `false`    | Bool        | Boolean false value                                                                                           |
| `void`     | Void        | Void literal (Unit value). Lowercase `void` is a value literal; uppercase `Void` is a type name (see §1.4.3). |

> **`Type` is not in this layer**: it has **no** dedicated `TokenKind` (there is no `Type` in the
> `TokenKind` enum in `src/frontend/core/lexer/tokens.rs`, and `keyword_from_str` has no
> corresponding branch), so the parser treats it as an ordinary identifier, while the type checker
> recognizes it as a metatype in type position. Therefore, in expression position, `Type` can be
> shadowed by a local binding. It is a **metatype name**, not a keyword.

#### 1.4.2 Variant Names

Variant names are recognized by the parser in **pattern** context (bare names are adjudicated
against the variant set of the scrutinee type; see §2.8); in **expression** context, constructing a
variant requires type qualification—`Result(Int, String).ok(5)`, `Option(T).some(v)`,
`Color.green()` (RFC-010 records and types: variant constructors are function-typed fields in a type
definition, and the bare name `ok(5)` is not a constructor call).

| Variant Name | Owning Type | Description                       |
| ------------ | ----------- | --------------------------------- |
| `some(T)`    | Option      | Option value variant construction |
| `ok(T)`      | Result      | Result success variant            |
| `err(E)`     | Result      | Result error variant              |

#### 1.4.3 Built-in Type Names

The following type names are pre-registered by the type checker and can be used directly in type
positions. They are also ordinary identifiers and may be rebound in local scopes.

| Type Name | Logical Correspondence | Description                                                                                                                                           |
| --------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`    | ⊤ (true/Unit)          | A zero-field product type with exactly one inhabitant (`void` literal; see §1.4.1)                                                                    |
| `Never`   | ⊥ (false/empty type)   | A type with zero variants and zero inhabitants. No expression can produce a `Never` value. `Never <: T` holds for every `T` (principle of explosion). |
| `Int`     | —                      | Signed integer                                                                                                                                        |
| `Float`   | —                      | Floating-point number                                                                                                                                 |
| `Bool`    | —                      | Boolean value: `true` / `false`                                                                                                                       |
| `Char`    | —                      | Unicode character                                                                                                                                     |
| `String`  | —                      | String                                                                                                                                                |

### 1.5 Identifiers

An identifier starts with a letter or an underscore, and subsequent characters may be letters,
digits, or underscores. Identifiers are case-sensitive.

Special identifiers:

- `_` is used as a placeholder, indicating that a value is to be ignored
- Identifiers beginning with an underscore represent private members

### 1.6 Literals

#### 1.6.1 Integers

```
Decimal     ::= [0-9][0-9_]*
Octal       ::= 0o[0-7][0-7_]*
Hex         ::= 0x[0-9a-fA-F][0-9a-fA-F_]*
Binary      ::= 0b[01][01_]*
```

#### 1.6.2 Floating-Point Numbers

```
Float       ::= [0-9][0-9_]* '.' [0-9][0-9_]* ([eE][+-]?[0-9][0-9_]*)?
```

#### 1.6.3 Strings

```
String      ::= '"' ([^"\\] | EscapeSequence)* '"'
Escape      ::= '\\' ([nrt'"\\] | UnicodeEscape)
Unicode     ::= 'u' '{' HexDigit+ '}'
```

#### 1.6.4 Collections

```
List        ::= '[' Expr (',' Expr)* ']'
Dict        ::= '{' String ':' Expr (',' String ':' Expr)* '}'
Array       ::= '[' Expr (',' Expr)* ']'   // When the target type annotation is Array(T, N), the literal becomes a fixed-length array
```

> **A dictionary literal requires at least one key-value pair**: `{}` is **not** an empty
> dictionary—it is an empty block (value `Void`; see [§2.9](#_2-9-block-expressions)). To create an
> empty dictionary, use the constructor `dict.new()`:
>
> ```yaoxiang
> empty = dict.new()                  // ✅ Empty dictionary
> d = { "a": 1 }                       // ✅ Dictionary literal
> wrong = {}                           // ❌ This is not a dictionary; it is an empty block (Void)
> ```
>
> **Content is the criterion**: The `Dict` grammar requires at least one `String ':' Expr`; `{}` has
> no content on which to base a decision, so it takes the zero form of the block structure. The
> non-empty form is self-describing through its content (`{ "k": v }` has a key-value pair →
> dictionary)—this is analogous to `f = { 5 }` being an `Int` value rather than a function: **the
> type is determined by the content**.

> Set has no literal grammar or runtime representation—when a requirement appears during set type
> planning, complete it following the Dict pattern (`std.set` + `HeapValue::Set`). The concrete type
> selected for a List/Dict literal is determined by the contextual type annotation: a bare literal
> and a `List(T)` annotation both resolve to a growable list—the growable list's type surface has
> the single name `Vec(T)`, and the `List(T)` annotation resolves to the same type surface as
> `Vec(T)` through source-name normalization; an `Array(T, N)` annotation applied directly to a
> literal resolves to a fixed-length array. Implicit List→Array conversion is prohibited.
>
> Array literal semantics:
>
> - The number of elements must equal N; otherwise, compilation fails with E1002. An empty literal
>   paired with a nonzero N is likewise rejected
> - Every element type must be compatible with T; otherwise, compilation fails with E1002
> - The grammatical form of N is an integer literal (which may be negative), a constant name, or a
>   constant expression beginning with a reference to a compile-time value parameter and continuing
>   with infix arithmetic, such as `2+3` or `N+1`. The folded value participates in count validation
>   (`2+3` has the same form as `5`)
> - Parse-time rejection: floating-point/string seeds (E0010) and incomplete expressions such as
>   `2+` (E0012); an identifier followed by `(` takes the constructor type path—a function call
>   cannot be used as a type-position argument (E1003)
> - When N is a symbolic constant, such as a function `const` parameter, for example
>   `Array(Int, n)`, count validation is deferred to the refinement type stage
> - v1 nested array literals (`Array(Array(Int,2),2) = [[1,2],[3,4]]`) are rejected at compile time
>   and require explicit construction layer by layer; the recursive landing point is deferred to a
>   later version

#### 1.6.5 List Comprehensions

```
ListComp    ::= '[' Expr ( 'for' Identifier 'in' Expr ( 'if' Expr )? )+ ']'
```

A comprehension contains one or more generator clauses, and the clauses are expanded as nested loops
from left to right. Each clause may have one `if` filter, whose condition must be `Bool`. Later
clauses may reference iteration variables bound by earlier clauses.

#### 1.6.6 Membership Tests

```
Membership  ::= Expr 'in' Expr
```

> `in` is a binary relational operator that returns `Bool`—`true` for a match and `false` for no
> match, without raising an error. The semantic distinction is: `[]` asserts existence and retrieves
> a value (failure is an error), whereas `in` asks whether it exists (a miss is a normal `false`).
> Supported right operands are List / Array / Dict (key set) / Tuple / String (substring) / Range
> (interval). `in` is a first-class Horn predicate and serves as the basis for compile-time provable
> propositions in the refinement type stage. (Set is removed from the list of right operands—Set has
> no runtime representation; see §1.6.4.)

### 1.7 Comments

```
// Single-line comment

/* Multi-line comment
   can span multiple lines */
```

### 1.8 Indentation Rules

Code must use four spaces for indentation; Tab characters are prohibited. This is a mandatory syntax
rule.

---

## Chapter 2: Grammar Rules

### 2.1 Expression Classification

```
Expr        ::= Literal
              | Identifier
              | FnCall
              | MemberAccess
              | IndexAccess
              | UnaryOp
              | BinaryOp
              | TypeCast
              | RangeExpr
              | ErrorPropagate
              | RefExpr
              | IfExpr
              | MatchExpr
              | Block
              | Lambda
```

### 2.2 Operator Precedence

| Precedence | Operators                   | Associativity |
| ---------- | --------------------------- | ------------- |
| 1          | `()` `[]` `.` `?`           | Left to right |
| 2          | `as`                        | Left to right |
| 3          | Unary prefix `!` `-` `+`    | Right to left |
| 4          | `*` `/` `%`                 | Left to right |
| 5          | `+` `-`                     | Left to right |
| 6          | `..`                        | Left to right |
| 7          | `<<` `>>`                   | Left to right |
| 8          | `&` `\|` `^`                | Left to right |
| 9          | `==` `!=` `<` `>` `<=` `>=` | Left to right |
| 10         | `and`                       | Left to right |
| 11         | `or`                        | Left to right |
| 12         | `if...else`                 | Right to left |
| 13         | `=` `+=` `-=` `*=` `/=`     | Right to left |

> **Unary prefix operators** (`!` `-` `+`) bind tightly: they bind less tightly than calls and
> member access, but more tightly than every binary operator. Thus `!a == b` ≡ `(!a) == b`
> (Zig-style semantics); `!` is a pure unary operation, does not participate in short-circuit
> control flow, and is orthogonal to the `and`/`or` keywords (which do short-circuit; RFC-010 is
> authoritative).

> **Range binding strength**: `..` has binding strength (6, 7)—the left 6 is lower than addition
> (7), while the right 7 consumes addition but not same-level `..`. Before-and-after comparison:
>
> | Expression   | Before the change (level 1, right-associative)                                                                       | After the change ((6,7), left-associative)                                           |
> | ------------ | -------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
> | `x in 1..10` | `x in 1..10` (`in`'s right operand is at level 4; `..` at level 1 cannot consume it, so parsing actually fails)      | `x in (1..10)`—the interval is the entire right operand of `in`                      |
> | `0..n+2`     | `(0..n)+2` (right-associativity trap: the upper bound is swallowed, causing `for` loops to fail directly with E3004) | `0..(n+2)`—the upper bound is an arithmetic expression                               |
> | `a == b..c`  | `a == (b..c)` (`..` at level 1 < `==` at level 3, so it is naturally taken as a whole)                               | `a == (b..c)`—**semantics unchanged**; `..` still binds more tightly than comparison |
> | `1..2*3`     | `(1..2)*3`                                                                                                           | `1..(2*3)`—the upper bound is an arithmetic expression                               |
> | `a..b..c`    | `a..(b..c)` (right-associative chain, yielding a meaningless Range nested in a Range)                                | `(a..b)..c`—**step form** (`c` is the step size)                                     |
>
> The net effect is that the compound upper bound in `for i in 0..n+2` changes from “parses
> successfully but fails with E3004” to “directly usable”; `x in 1..10` changes from “cannot be
> parsed” to “an interval check”; and `a..b..c` changes from “meaningless nesting” to a “step
> component.” Level 6 falls between `+` (level 5) and `<<` (level 7), following mathematical
> convention: an interval is a tightly binding construct, and its upper bound is naturally a
> complete arithmetic expression.
>
> **Integer shifts**: `Int` is a signed 64-bit integer, and `>>` is an **arithmetic right shift**
> (the high bits are filled with the sign bit): `-8 >> 1 == -4`, `-1 >> 1 == -1`; `<<` is a left
> shift that fills the low bits with zeros. The shift amount is interpreted as an unsigned 32-bit
> value and must be less than 64; otherwise, a runtime error E6007 is reported with the source
> location. Both negative shift amounts and the usual `>= 64` shift amounts fail; bits are never
> silently taken modulo 64. Overflow of the value itself, where bits are shifted out, is not an
> error.
>
> **Integer division and modulo**: `/` truncates toward zero; `%` computes the remainder, whose sign
> follows the divisor (RFC-011b): `-7 / 2 == -3`, `-7 % 2 == 1`, `-7 % -2 == -1`. The two operators
> do not satisfy the identity `a == (a / b) * b + a % b`: when `a = -7` and `b = 2`, the right-hand
> side is `-5`.

### 2.3 Function Calls

```
FnCall      ::= Expr '(' ArgList? ')'
ArgList     ::= Expr (',' Expr)* (',' NamedArg)* | NamedArg (',' NamedArg)*
NamedArg    ::= Identifier '=' Expr
```

Named arguments use `name = value` (RFC-010 §Function Definitions, RFC-011 §Constructor Forms).
Positional arguments must precede named arguments; parameters designated by name may appear in any
order among the named arguments:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

add(3, 5)          // Positional
add(a = 3, b = 5)  // Named
add(b = 5, a = 3)  // Any order
add(3, b = 5)      // Mixed, with positional arguments first
```

An incorrect name in a named argument reports **E1014**. If a positional argument and a named
argument occupy the same formal-parameter slot, or if a positional argument appears after a named
argument, **E1111** is reported. Naming the same formal parameter more than once reports **E1015**.
A mismatched argument count reports **E1010** (see the RFC-013 error code table).

**Unnamed parameters and named arguments**: A signature parameter slot may use the bare type form
(`mk: (Int, Int) -> Int`). This is an **unnamed typed parameter**—type constraints apply
positionally, while the name belongs to the implementation (the lambda header provides it; see the
shorthand rules in [RFC-007](../../rfc/accepted/007-function-syntax-unification.md)) and is not part
of the contract. An unnamed parameter cannot be referenced by a named argument because it has no
name; it can only be passed positionally. To include names in the contract, use
`mk: (a: Int, b: Int) -> Int`. A bare identifier must be a declared type; if the type cannot be
resolved, an error is reported (see [type-system §3.5](type-system.md#35-函数类型)).

**Conversely, for named parameters**: the name enters the contract, and the declaration is
authoritative. Parameter names in the implementation header (the formal-parameter list after `=>`)
are merely local names within the body and bind **positionally**—in `f: (a: Int) -> Int = (b) => b`,
the implementation header uses `b`, while callers still write `f(a = 7)`. Type annotations in the
implementation header are used only for comparison, and a mismatch reports **E1011**. If the
implementation header has more parameters than the declaration's runtime formal-parameter slots,
**E1112** is reported (`f: () -> Int = (a: Int) => a`)—in both cases, the declaration is the
authoritative source. At the type level, arity is checked according to the declaration.

### 2.4 Member Access

```
MemberAccess::= Expr '.' Identifier
```

### 2.5 Index Access

```
IndexAccess ::= Expr '[' Expr ']'
```

> **Three-layer semantics (RFC-011b)**: `a[i]` dispatches according to the type of `a`—① built-in
> containers (List/Vec/Array/Dict/Tuple) use the native index instruction (fast path); ②
> user-defined types that implement the `Index` interface dispatch to their `index` method
> (instantiating `Index(Grid, Int, Float)` in the type body and providing the `Grid.index` method);
> ③ RFC-004's `f[0]` positional binding exists only in binding declarations and does not use this
> grammar. The key of a multidimensional index `a[0, 1]` is packed as a tuple. Other types that do
> not implement `Index` are rejected at the type level.

### 2.6 Type Conversion

```
TypeCast    ::= Expr 'as' TypeExpr
```

A type conversion is written as `expr as Type`.

### 2.7 Conditional Expressions

```
IfExpr      ::= 'if' Expr Block ('else' 'if' Expr Block)* ('else' Block)?
```

### 2.8 Pattern Matching

```
MatchExpr    ::= 'match' Expr '{' MatchArm (ArmSeparator MatchArm)* '}'
MatchArm     ::= Pattern ('|' Pattern)* ('if' Expr)? '->' Expr
ArmSeparator ::= ',' | <换行>
Pattern     ::= Literal
              | Identifier
              | Wildcard
              | RangePattern
              | StructPattern
              | TuplePattern
              | EnumPattern
              | OrPattern
RangePattern ::= ('-')? Literal '..' ('-')? Literal   // Endpoints may have a negative-sign prefix; negative values are normalized—see “Range Patterns” below
```

> **Branch arrows and separators**: Branches use `->`; `=>` is used only for lambdas. Branches are
> separated by a newline or `,`—the same rule as “newline or `;`” for statements
> ([RFC-038](../../rfc/accepted/038-statement-termination.md)).

> **Variant-set requirements for variant destructuring** (RFC-010b): `EnumPattern` supports bare
> variant names (`ok(v)`, `some(x)`) and qualified path forms (`Result.ok(v)`,
> `result.Result.err(_)`, `Option.none()`, `Option.none`), adjudicated by the scrutinee, and
> requires the scrutinee's type to be a **sum type with a present variant set**. The type name and
> module prefix in a qualified form must match the scrutinee; otherwise, E1002 is reported. Omitting
> parentheses for a variant with a payload, such as `Option.some`, reports an argument-count
> mismatch, E1010. A variant set enters the checker only through a type definition or a `use`
> import—`Result`/`Option` are defined by `std.result`/`std.option`, and `use std.result` /
> `use std.option` must appear before use (whole-module and grouped `use std.{...}` forms have equal
> standing); otherwise, variant destructuring reports E1002. Exhaustiveness is determined on the
> same basis: a fallback arm is exempt from exhaustiveness; without a fallback arm, the complete
> variant set is checked. See RFC-010b §Exhaustiveness and Reachability for the criteria for
> fallback patterns and complete variant coverage—`some(5)` covers only the value 5 and does not
> count as coverage of the `some` variant.

> **Pattern bindings, or-patterns, and guards** (RFC-010b):
>
> - **Binding**: A bare identifier in a pattern introduces a **new name**—it is neither a comparison
>   nor an assignment. The name is visible **within the arm**, shadows an outer variable of the same
>   name, and expires when the arm is left. The discriminant (the `ok` in `ok(v)`) is adjudicated by
>   the scrutinee's variant set; a bare name that is not found is a binding.
> - **Or-patterns**: `p1 | p2` tries alternatives in order; if a non-final alternative fails, the
>   next is tried, and if the final alternative fails, control proceeds to the next arm. All
>   alternatives must bind the **same set of names**; otherwise, E1033 is reported. A binding with
>   the same name exists only once at the arm level, and the body necessarily reads the value
>   written by the matching alternative.
> - **Guards**: After a pattern matches, the `if` condition is evaluated, and pattern bindings are
>   visible to it. The condition must yield `Bool`; if it is false, control proceeds to the next
>   arm. An arm **with a guard does not count toward exhaustive coverage** (the guard may fail), but
>   a repeated variant arm with a guard is reachable because it refines the preceding arm.
> - **Diagnostics**: Missing branch E1030, unreachable E1031, duplicate binding within the same
>   pattern E1032, inconsistent or-pattern bindings E1033, and missing field in a struct pattern
>   E1034; see the [Error Code Reference](../error-code/E1xxx.md) for the code table and wording.
>
> **Range patterns** (issue #405): `lo..hi` is a **closed-interval test**—over the Int domain,
> `x matches lo..hi ⟺ lo <= x <= hi`, so both 80 and 89 match `80..89`. The endpoints must be
> **integer literals** (a negative-sign prefix is normalized to a negative value, such as `-5..-1`);
> other literal types (Float/Bool/String/Char) are syntactically valid but rejected by type checking
> (E1002; Float ranges are not supported in the first version). An identifier endpoint in pattern
> position is a binding name with no matching semantics, and the syntax layer rejects it (E0010).
> When both endpoints are decidable at compile time, a reversed range (`lo > hi`) is empty, never
> matches, and is reported as unreachable (E1031); a repeated range arm with the same endpoints is
> likewise reported as E1031.
>
> Exhaustiveness interaction: A range pattern belongs to the same category as a literal
> pattern—**checked, partially covering, and non-fallback**. The Int value domain is open, so a
> range arm cannot be exhaustive; a match with a range arm still requires a wildcard/identifier arm
> as a fallback (E1030). A range arm may serve as an alternative in an or-pattern and may have a
> guard (a failed guard proceeds to the next arm, consistent with existing guard rules).
>
> **Semantic separation from §2.12 Range expressions**: A pattern-position `lo..hi` does not
> construct a Range value; it only makes a branch decision, with closed-endpoint semantics. An
> expression-position `a..b` (`for` iteration, `in` interval checks, and Range as a first-class
> value) retains its left-closed, right-open semantics. The two `..` semantics are intentionally
> separate: a pattern is a decision predicate over a discrete value domain, whereas an expression
> constructs an iteration sequence.

### 2.9 Block Expressions

```
Block       ::= '{' Stmt* Expr? '}'
```

> **Statement termination rules**: The separation and newline behavior between Stmts (`;` as an
> explicit separator, newline termination, the continuation-line exception, and a leading `(`/`[`
> never merging) is defined by [RFC-038](../../rfc/accepted/038-statement-termination.md);
> **adjacent statements without a separator are a syntax error**. The same rule—newline or explicit
> separator—is used for match arms (see §2.8).

#### 2.9.1 The Three Forms of `{`

In expression position, `{` has exactly three interpretations, determined in a single pass by its
**content**:

| Form                   | Notation          | Type                     | Example          |
| ---------------------- | ----------------- | ------------------------ | ---------------- |
| **Empty block**        | `{}`              | `Void`                   | `x: Void = {}`   |
| **Dictionary literal** | `{ "k": v, ... }` | `Dict(K, V)`             | `d = { "a": 1 }` |
| **Block**              | `{ Stmt* Expr? }` | Trailing expression type | `y = { 1 + 1 }`  |

**Decision order**:

1. `{}` (no content) → **empty block**, value `Void`
2. The first element is a `String ':' Expr` key-value pair → **dictionary literal**
3. Otherwise → **block**, whose value is given by the trailing expression

> **Why `{}` is not an empty dictionary**: The “emptiness” of an empty dictionary cannot describe
> itself (it could be either `Dict(K, V)` or an empty block), while the dictionary grammar
> [§1.6.4](#_1-6-4-collections) requires at least one key-value pair. When there is no content on
> which to base a decision, the zero form of the block structure is used: this is consistent with
> `unsafe {}` / `spawn {}` and introduces no special case. Use `dict.new()` for an empty dictionary.
>
> **Why functions require an annotation**: `f = { stmt }` is a **value** (the trailing expression's
> type), not a function. To define a function, specify an Fn annotation: `f: () -> Int = { 5 }`.
> This follows the same principle as dictionaries: **the type is determined by the content**, not by
> whether an annotation is present. (See
> [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md), Appendix D.)

**Unified semantics**: The value of every `{}` block is given by its **trailing expression**, and
`return` is a nonlocal exit of type `Never`.

| Block Type    | Value Source        | Empty Block `{}` |
| ------------- | ------------------- | ---------------- |
| Ordinary `{}` | Trailing expression | `Void`           |
| `unsafe {}`   | Trailing expression | `Void`           |
| `spawn {}`    | Trailing expression | `Void`           |

**Core principles** (see [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md) for
details):

- **A block's value = the trailing expression** (the last expression); it is the sole exit, with no
  exceptions
- If the final item is an **assignment statement**, the block's value is `Void`; to obtain `Void`
  explicitly, write `Void`
- **`return` exits the nearest function boundary** (passing out of every block rather than
  “returning to the block”) and has type `Never`; `Never <: T` holds for any type (principle of
  explosion), so it may appear in any return-type position. The module initialization layer (Script
  top level) has no function boundary, so `return` is rejected at compile time there (`E1109`; see
  §3.11)
- An expression of the form `= expr` directly yields a value

```yaoxiang
// Ordinary {} block: the tail expression provides the value
result = {
    x = compute()
    x                // The block's value
}

// unsafe {} block: the tail expression provides the type definition
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void
    }
    SqliteDb         // The block's value
}

// spawn {} block: the tail expression provides the result
(a, b) = spawn {
    result1 = fetch("url1"),
    result2 = fetch("url2")
    (result1, result2)   // The block's value
}

// return: pass through blocks and exit the function
f: (n: Int) -> Int = {
    if n < 0 {
        return 0     // Exit the if block and function body, exiting the function
    }
    n * 2            // Tail expression
}
```

#### Is `name = { ... }` a Function or a Block Value?

`name = { ... }` may be either a function definition (RFC-007 “Empty-Parameter Minimum”) or a
block-value binding. It is resolved by **annotation first, with function as the default** (RFC-010a
Appendix D):

| Case                                  | Result          | Example                            |
| ------------------------------------- | --------------- | ---------------------------------- |
| The value is a Lambda (`=>`)          | Function        | `f = () => 5` → `f()` = 5          |
| The annotation is a function type     | Function        | `f: () -> Int = { 5 }` → `f()` = 5 |
| The annotation is a non-function type | **Block value** | `x: Int = { 5 }` → `x` = 5         |
| No annotation                         | Function        | `f = { 5 }` → `f()` = 5            |

**The annotation is the type**: `x: Int = ...` declares that `x` is an `Int`, so `{ ... }` evaluates
to an `Int`; `f: () -> Int = ...` declares that `f` is a function, so `{ ... }` is the function
body.

To evaluate `{ ... }` immediately, **simply specify the target type** (no new syntax is needed):

```yaoxiang
// Block value: evaluated immediately
x: Int = {
    y = 5
    y            // x = 5
}

// Function: defaults to a function when no annotation is present
f = { 5 }        // f() = 5
```

#### Nested Function Types: Currying or Returning a Function?

A nested function type on the right-hand side of `->` has two interpretations, distinguished by
**parentheses** (RFC-004):

| Notation                        | Meaning                | Invocation               |
| ------------------------------- | ---------------------- | ------------------------ |
| `(a: Int) -> (b: Int) -> Int`   | **Currying**           | `f(1)(2)`                |
| `(a: Int) -> ((b: Int) -> Int)` | **Returns a function** | `g(1)` yields a function |

The basis is: **the annotation is the type**. `g: (a: Int) -> ((b: Int) -> Int)` declares that
`g(1) : (b: Int) -> Int`, so the value of `g(1)` is the returned function.

```yaoxiang
// Currying: apply the two parameter segments one layer at a time
add: (a: Int) -> (b: Int) -> Int = { a + b }
add(1)(2)        // → 3

// Returning a function: the outer segment takes one parameter, and the returned value is the function
adder: (n: Int) -> ((x: Int) -> Int) = (x) => x + n
adder(10)(5)     // → 15
h = adder(10)    // The returned function can be stored in a variable and passed around
```

An unparenthesized nested `Fn` always uses currying (including RFC-011's type-parameter form):

```yaoxiang
identity: (T: Type) -> (x: T) -> T = (x) => x   // Currying
identity(5)      // → 5
```

**Type checking**: The parentheses declare the return type, and the body must produce that type.
`f: () -> (() -> Int) = { 7 }` is an error—the expected type is `() -> Int`, but the actual type is
`Int` (E1002).

### 2.10 Lambda Expressions

```
Lambda      ::= '(' ParamList? ')' '=>' Expr
            |  '(' ParamList? ')' '=>' Block
            |  Identifier '=>' Expr

裸单参形态（`Identifier '=>' Expr`）只允许**单个标识符、不带类型注解**；多参或带注解一律用括号式。
```

Lambda header parameters must be **named**: the name is the only way to reference a parameter within
the body. A bare type item belongs only to the signature slot, while the name is provided by the
lambda header—see [type-system §3.5](type-system.md#35-函数类型) for the two forms of signature
parameter and the ownership of names.

### 2.11 Error Propagation Operator

```
ErrorPropagate ::= Expr '?'
```

The `?` operator is postfix and has the same precedence as `.`. For the `Result(T, E)` type:

- When `Ok(v)`, extract the value `v` and continue execution
- When `Err(e)`, propagate the error upward (`return Err(e)`)

```yaoxiang
process: (data: Data) -> Result(Data, Error) = {
    validated = validate(data)?     // Extract the value on success; propagate upward on failure
    transform(validated)
}
```

### 2.12 Range Expressions

```
RangeExpr   ::= Expr '..' Expr ('..' Expr)?
```

`..` creates a range value (Range is a first-class value, not syntactic sugar).

```yaoxiang
for i in 0..10 { print(i) }
slice = array[0..5]

// Range is a value: bind it, pass it, and test membership
r = 1..10
assert.assert(5 in r, "membership")
for i in r { print(i) }

// Step form (third component, default 1)
for i in 0..10..2 { print(i) }  // 0, 2, 4, 6, 8
for i in 10..0..(-2) { print(i) }  // 10, 8, 6, 4, 2
```

> **Step semantics**: In `a..b..c`, `c` is the step size. The literal `c = 0` is rejected at compile
> time; a dynamic `c` undergoes a runtime zero check (E6001 family; promoted to Result once the
> error system is implemented). `c < 0` is legal, and the interval direction reverses with the sign
> (`10..0..(-2)` descends).
>
> **Separation in pattern position**: A match range pattern `lo..hi` (§2.8) does not construct a
> Range value; its endpoints use closed-interval decision semantics. The expression-position `a..b`
> in this section retains left-closed, right-open semantics.

### 2.13 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

`ref` creates shared ownership. The compiler automatically selects Rc (single-task) or Arc
(cross-task).

```yaoxiang
data = ref heavy_data
spawn { use(data) }   // Across tasks: the compiler automatically selects Arc
```

### 2.14 unsafe Expressions

```
UnsafeExpr  ::= 'unsafe' Block
```

`unsafe` blocks are used to define opaque types and manipulate raw pointers. Use `return` to return
the type definition to the enclosing scope.

**Semantics**:

- Types and raw-pointer operations are allowed in `unsafe {}`
- The returned type is available outside `unsafe {}`
- Accessing the type's fields requires unsafe permission

```yaoxiang
// Define an opaque type in an unsafe block
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void  // Raw pointer
    }
    return SqliteDb
}

// SqliteDb is available outside the unsafe block
db = sqlite3_open("test.db")
```

### 2.15 Scope

**Basic rules**:

- Every `{}` block creates a scope
- An inner scope can access variables from an outer scope
- An outer scope cannot access variables from an inner scope
- Variable declarations follow the “assignment first” principle

```yaoxiang
// Block scope
{
    x = 10
    // x is visible within this scope
}
// x is not visible outside this scope

// Function scope
add: (a: Int, b: Int) -> Int = {
    result = a + b
    return result
}
// result is not visible outside the function
```

**Variable declarations and shadowing**:

- `x = value`: search outward along the scope chain for x; if found, assign to it; otherwise,
  declare a new binding
- `mut x = value`: explicitly declare a new mutable binding; an outer binding of the same name is
  prohibited
- Within the same scope, any name may be declared only once

> **Detailed definition**: See [Module System Specification](modules.md#第四章作用域) for the
> complete scope rules, variable declarations, and shadowing mechanism.

---

## Chapter 3: Statements

### 3.1 Statement Classification

```
StmtList    ::= Stmt (StmtSep Stmt)*
StmtSep     ::= ';' | <换行>
Stmt        ::= LetStmt
              | DestructureStmt
              | ExprStmt
              | ReturnStmt
              | BreakStmt
              | ContinueStmt
              | IfStmt
              | MatchStmt
              | WhileStmt
              | ForStmt
              | SpawnStmt
```

### 3.2 Variable Declarations

```
LetStmt     ::= ('mut')? Identifier (':' TypeExpr)? '=' Expr
```

#### 3.2.1 Destructuring Assignment

```
DestructureStmt ::= '(' Pattern (',' Pattern)* ')' '=' Expr
```

Bind the elements of the right-hand value to the patterns by position. A bare identifier in a
pattern introduces a **new name** (the same rule as match patterns); it is neither a comparison nor
an assignment to an existing name. The arity of the right-hand value must equal the arity of the
destructuring pattern.

```yaoxiang
(a, b) = (1, 2)
```

### 3.3 return Statements

```
ReturnStmt  ::= 'return' Expr?
```

**Semantics**: `return` is a **nonlocal exit** that exits the nearest **function boundary** (passing
out of every block—including `if` / `while` / `for` / `match` / bare blocks / `spawn` / `unsafe`)
and hands the value to the caller. It does **not “return to the block.”**

**Type**: `return e : Never` (`e : T`). `Never <: T'` holds for any `T'` (principle of explosion;
see [Type System §2.2](type-system.md)), so `return` may appear in any return-type position without
requiring an additional rule.

**Relationship with block evaluation**: A block's value is always the **trailing expression** (see
§2.9). As a block, `{ return n }` has the value `n` and the type `Never`; at the same time, `return`
exits the function. **Both facts hold simultaneously**, coexisting through the principle of
explosion.

`return` and the trailing expression together make “early return” possible, without requiring a
special rule that `return` targets a function—see
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1          // Exit the if block and exit the function (type Never)
    }
    n * factorial(n - 1)  // Tail expression = the block's value
}
```

### 3.4 break Statements

```
BreakStmt   ::= 'break'
```

**Semantics**: Immediately terminate the innermost enclosing `while`/`for` loop, transferring
control to after that loop's body.

- **Exits only the nearest level**: `break` always acts on the innermost loop that contains it. When
  nested loops must be exited by more than one level, extract the inner loop into a function and use
  `return`, or use a flag (break/continue have no labels; if loop labels are introduced in the
  future, they will follow the loop-declaration-side syntax through the RFC process and be
  adjudicated together with the proof pipeline's multi-exit design)
- **Permitted only inside a loop body**: `break` may appear only in a `while`/`for` loop body
  (including nested blocks/if/match statements). Appearing outside a loop produces a compile-time
  error (E1102 `'break' outside of a loop`)
- **Does not affect termination proofs**: `break` does not participate in termination reasoning—it
  neither provides a measure nor constitutes a decrement step for one. The loop's termination
  obligation is unrelated to `break` and is triggered by refinement types (see
  [type-system §8.5](type-system.md#85-terminates终止测度谓词)).
- **Borrowing semantics**: A break control-flow edge participates in the structural cut of
  RFC-009a's reverse-BFS liveness analysis (iterations exited by the break do not participate in
  back-edge liveness inference)

```yaoxiang
mut i = 0
while i < 10 {
    i = i + 1
    if i == 3 {
        break              // Control flow moves after the loop; i == 3
    }
}

// Nested loops: break only exits the inner loop
while j < 3 {
    while k < 10 {
        if k == 2 { break }    // Only terminates the inner loop
    }
    j = j + 1                  // This point is reached on every outer iteration
}
```

### 3.5 continue Statements

```
ContinueStmt::= 'continue'
```

**Semantics**: Skip the remaining statements in the current iteration and proceed directly to the
next iteration of the innermost enclosing loop—`while` re-evaluates its condition, and `for` obtains
the next element.

- **Acts only on the nearest level**: Same as `break`, with no labels
- **Permitted only inside a loop body**: Appearing outside a loop produces a compile-time error
  (E1102)

```yaoxiang
mut sum = 0
mut n = 0
while n < 5 {
    n = n + 1
    if n == 3 {
        continue           // Skip the accumulation below; n == 3 is not included
    }
    sum = sum + n
}
// sum == 12 (1 + 2 + 4 + 5)
```

### 3.6 if Statements

```
IfStmt      ::= 'if' Expr Block ('else' 'if' Expr Block)* ('else' Block)?
```

### 3.7 match Statements

```
MatchStmt   ::= 'match' Expr '{' MatchArm+ '}'
```

### 3.8 while Statements

```
WhileStmt   ::= 'while' Expr Block
```

### 3.9 for Statements

```
ForStmt     ::= 'for' 'mut'? Identifier 'in' Expr Block
```

#### 3.9.1 Semantics: Each Iteration Creates a New Binding

**Every iteration creates a new loop-variable binding.**

```yaoxiang
// Example: for i in 1..5
for i in 1..5 {
    print(i)
}
```

**Execution process**:

| Iteration | Loop-variable behavior                                                                                        |
| --------- | ------------------------------------------------------------------------------------------------------------- |
| 1st       | Creates a new binding `i = 1`, executes the loop body, and prints 1                                           |
| 2nd       | Creates a new binding `i = 2` (the previous binding has been destroyed), executes the loop body, and prints 2 |
| 3rd       | Creates a new binding `i = 3`, executes the loop body, and prints 3                                           |
| 4th       | Creates a new binding `i = 4`, executes the loop body, and prints 4                                           |
| End       | The loop body ends and the binding is destroyed                                                               |

**Key point**: After each iteration ends, the binding created during that iteration is destroyed.
The next iteration is an entirely new binding, unrelated to the binding from the previous iteration.

#### 3.9.2 Difference Between for and for mut

| Syntax              | Loop-variable mutability | Description                                     |
| ------------------- | ------------------------ | ----------------------------------------------- |
| `for i in 1..5`     | Immutable                | The binding cannot be modified in the loop body |
| `for mut i in 1..5` | Mutable                  | The binding can be modified in the loop body    |

```yaoxiang
// Valid: each iteration binds a new value; no modification is needed
for i in 1..5 {
    print(i)  // Read the value of i
}

// Error: an immutable binding cannot be modified
for i in 1..5 {
    i = i + 1  // Error: cannot modify an immutable binding
}

// Valid: use for mut to allow modifying the binding
for mut i in 1..5 {
    i = i + 1  // Modifying the binding is allowed
}
```

#### 3.9.3 Shadowing Checks

YaoXiang prohibits variable shadowing. A for-loop variable cannot have the same name as a variable
in an outer scope:

```yaoxiang
// Error: i has already been declared outside
i = 10
for i in 1..5 {
    print(i)
}

// Correct: use a different variable name
i = 10
for j in 1..5 {
    print(j)
}
```

This rule applies to all code blocks. See [4.3 Shadowing Rules](modules.md#43-遮蔽规则).

### 3.10 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' Expr (',' Expr)* '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' 'mut'? Identifier 'in' Expr '{' Expr '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
```

**spawn block**: Explicitly declares a concurrency region, and the expressions in the block execute
concurrently.

```yaoxiang
(result_a, result_b) = spawn {
    parse(fetch("url1")),
    parse(fetch("url2"))
}
```

**spawn loop**: A data-parallel loop.

```yaoxiang
results = spawn for item in items {
    process(item)
}
```

**A spawn block captures outer variables** (RFC-024 §2.3, value-capture semantics):

- A reference from the block body to an outer variable is a **Move value capture**: the value is
  snapshotted into the closure environment at the spawn creation point, and the block body reads it
  through the environment (LoadUpvalue)
- **Primitives** (Int/Float/Bool/Char) are copied, and the outer variable is unaffected
- For **handle types** (Struct/String/List, etc.), the snapshot copies the handle and shares the
  underlying object; in the Embedded runtime (the default), the same thread and heap make the handle
  valid
- Sharing between multiple tasks requires an explicit `ref` (§2.13; the compiler automatically
  selects Rc/Arc)
- A `return` within the block that references an outer variable captures it in the same way

```yaoxiang
t1 = 1 + 1
t2 = 2 + 2
result = spawn {
    return t1 + t2    // t1/t2 are value-captured; result == 6
}
```

---

### 3.11 Program Entry and Top-Level Statements

From the compiler's perspective, a source file has two roles, **determined by whether
`yaoxiang.toml` exists**:

| Role       | Determination                                       | Program body                                                                        |
| ---------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Script** | A single file run directly, without `yaoxiang.toml` | **Top-level statements** (executed in written order); `main` is an ordinary binding |
| **Bin**    | `yaoxiang.toml` exists                              | The **`main` function**; executable statements are prohibited at the top level      |

#### Script: Top-Level Statements Are the Program

Without a manifest, the file is a “script,” and **top-level statements execute in written order**
(top-level **binding initialization** as a whole comes first; see
[Top-Level Binding Initialization](#top-level-binding-initialization) below):

```yaoxiang
use std.io
io.println("hello")          // Execute directly
x: Int = { 42 }              // Top-level binding: initialized at runtime
io.println(x)                // 42
```

In this mode, `main` is **not special**—it is merely an ordinary binding. To run `main`, it must be
called explicitly:

```yaoxiang
use std.io
main: () -> Void = { io.println("only runs if called") }

main()                       // ← This line is required
```

> **Why is `main` not invoked automatically?** The top-level statements are already the program
> body. If `main` were also invoked implicitly, a script that explicitly writes `main()` would
> execute twice. The two rules cannot coexist, so Script mode has only one execution entry point:
> “top-level statements.”

The top level must likewise **not use `return`**: a Script's top level is the module initialization
layer and has no function boundary to exit (RFC-010a Rule ②), so compilation reports `E1109`. To end
a top-level sequence early, place it in a function and control the exit at the call site.

#### Bin: `main` Is the Entry Point

When a manifest is present, the file is an “executable target.” In this case:

- It must define a **binding** named `main`, whose value may be either a value or a function (#388's
  final decision: the entry point is determined by the existence of the binding—a function is
  already a value, and the two merely use different evaluation strategies): a function-valued `main`
  is called with zero arguments at entry; a value-valued `main` is evaluated during initialization,
  which executes it
- Executable statements are not allowed at the top level—the program body is `main`

```yaoxiang
main: () -> Void = {
    print("hello")
}
```

A value-valued `main` is equally valid—evaluating it during initialization executes it, and
evaluation occurs within the initialization sequence (global bindings follow topological order,
while independent bindings follow source order):

```yaoxiang
main = {
    print("hello")
}
```

A missing `main` is a compile error (without `main`, all functions are unreachable). A non-callable
value-valued `main`, such as `main: Int = 5`, is valid but has no observable effect—comparable to an
empty Rust `fn main() {}`.

> **Library files**: Files imported by other files with `use`, or files referenced by `[lib].path` /
> `[exports]`, do not require `main`—they are not program entry points.

#### Top-Level Binding Initialization

Top-level binding initializer values are **evaluated at runtime** and are not required to be
compile-time constants:

```yaoxiang
answer: Int = { 42 }              // Block value
inc: (Int) -> Int = (x) => x + 1
computed: Int = inc(41)           // Function call
```

Initialization executes in **dependency order**, independently of written order (dependencies are
initialized first; bindings without dependencies follow declaration order):

```yaoxiang
derived: Int = base * 3           // References base, which is declared later
base: Int = 7                     // Initialized first (topological sort)
```

Furthermore, **all binding initialization precedes the execution of top-level statements**—side
effects in binding initializers occur before any top-level statement, regardless of how the two are
interleaved in the source:

```yaoxiang
print("a")                        // Executes later
x = { print("b") }                // Executes first (all binding initialization comes first)
print("c")                        // Output order: b, a, c
```

A cyclic dependency is a compile error (the names on the cycle are listed):

```yaoxiang
a: Int = b + 1
b: Int = a + 1                    // Error: a → b → a
```

> **Design basis**: RFC-029f (file-role model) and RFC-010a Appendix D (block-binding resolution).

---

## Appendix: Syntax Quick Reference

### A.0 Keywords (17)

```
use     spawn   ref     mut
if      else    match   while   for
in      return  break   continue
as      unsafe  and     or
```

`type` is no longer a keyword (RFC-010; use `Name: Type = { ... }` instead); `pub` was removed
wholesale under RFC-029g and reverted to an ordinary identifier. Literal reserved words `true` /
`false` / `void` are described in §1.4.1; the metatype name `Type` and the built-in type names
`Void` / `Never` / `Int` / `Float` / `Bool` / `Char` / `String` are described in §1.4.3.

### A.1 Control Flow

```
if Expr Block (else if Expr Block)* (else Block)?
match Expr { MatchArm+ }
while Expr Block
for 'mut'? Identifier 'in' Expr Block
break | continue          // Only within loop bodies (§3.4 / §3.5)
```

### A.2 Error Handling

```
Expr '?'              // Error propagation (Result type)
```

### A.3 match Syntax

```
match value {
    pattern1 -> expr1,
    pattern2 if guard -> expr2,
    _ -> default_expr,
}
```

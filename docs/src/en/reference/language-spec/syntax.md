# Syntax Specification

This document defines the syntax specification of the YaoXiang programming language, including
lexical structure, grammar rules, and operator precedence.

---

## Chapter 1: Lexical Structure

### 1.1 Source Files

YaoXiang source files must use UTF-8 encoding. Source files usually use the `.yx` extension.

### 1.2 Lexical Token Categories

| Category   | Description                        | Examples                  |
| ---------- | ---------------------------------- | ------------------------- |
| Identifier | Starts with a letter or underscore | `x`, `_private`, `my_var` |
| Keyword    | Predefined reserved words          | `use`, `mut`, `and`       |
| Literal    | Fixed value                        | `42`, `"hello"`, `true`   |
| Operator   | Operator symbol                    | `+`, `-`, `*`, `/`        |
| Separator  | Syntactic separator                | `(`, `)`, `{`, `}`, `,`   |

### 1.3 Keywords

YaoXiang has **17 keywords** (`keyword_from_str` in `src/frontend/core/lexer/state.rs`, with each
one corresponding to a `TokenKind`):

```
use     spawn   ref     mut
if      else    match   while   for
in      return  break   continue
as      unsafe  and     or
```

`and` / `or` are **keywords** for logical AND / OR (Zig-style; `and` has higher precedence than
`or`, see levels 10–11 in §2.2); unary negation is the symbol `!`, which is orthogonal to them.

These keywords have special meanings in every context and cannot be used as identifiers.

> **`type` is no longer a keyword** (RFC-010): use the `Name: Type = { ... }` notation to define a
> type. Both `keyword_from_str` and the header of the `TokenKind` enum
> (`src/frontend/core/lexer/tokens.rs`) are marked with “RFC-010: 'type' keyword removed”.
>
> **`pub` is no longer a keyword** (accepted on 2026-10-02 in RFC-029g): the language has no
> visibility mechanism. `pub` has been removed entirely from the lexer, AST, type checker, dead-code
> exemptions, formatter, and LSP ([RFC-029g](../../rfc/accepted/029g-remove-pub-and-auto-bind.md)).
> It is now an ordinary identifier—the old form `pub x = 1` reports undefined name E1001. All
> top-level bindings are importable by default, and modifiers make no difference to visibility
> ([RFC-029](../../rfc/accepted/029-module-semantics.md)).

### 1.4 Reserved Words

YaoXiang's "reserved words" are divided into three layers, recognized at different stages by the
parser and type checker:

#### 1.4.1 Literal Reserved Words

The parser treats the following literal identifiers as separate tokens, so they cannot be used as
ordinary identifiers:

| Identifier | Owning Type | Description                                                                                                   |
| ---------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `true`     | Bool        | Boolean true value                                                                                            |
| `false`    | Bool        | Boolean false value                                                                                           |
| `void`     | Void        | Void literal (Unit value). Lowercase `void` is a value literal; uppercase `Void` is a type name (see §1.4.3). |

> **`Type` is not in this layer**: it does **not** have a separate `TokenKind` (it is absent from
> the `TokenKind` enum in `src/frontend/core/lexer/tokens.rs`, and `keyword_from_str` has no
> corresponding branch). The parser treats it as an ordinary identifier, and the type checker
> recognizes it as a meta type in type position. Therefore, `Type` can be shadowed by a local
> binding in expression position. It is a **meta-type name**, not a keyword.

#### 1.4.2 Variant Names

Variant names are recognized by the parser in **pattern** contexts (bare names are adjudicated
according to the scrutinee type's variant set; see §2.8). In **expression** contexts, constructing a
variant requires type qualification—`Result(Int, String).ok(5)`, `Option(T).some(v)`,
`Color.green()` (RFC-010 record type and types: variant constructors are function-typed fields in
the type definition, so the bare name `ok(5)` is not a constructor call).

| Variant Name | Owning Type | Description                        |
| ------------ | ----------- | ---------------------------------- |
| `some(T)`    | Option      | Constructs an Option value variant |
| `ok(T)`      | Result      | Result success variant             |
| `err(E)`     | Result      | Result error variant               |

#### 1.4.3 Builtin Type Names

The following type names are pre-registered by the type checker and can be used in type position
without importing them. The parser treats them as ordinary identifiers—**they are not reserved words
and can be shadowed by local bindings (not recommended)**.

| Type Name | Logical Correspondence | Description                                                                                                                                           |
| --------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`    | ⊤ (true/Unit)          | A zero-field product type with exactly one inhabitant (the `void` literal; see §1.4.1).                                                               |
| `Never`   | ⊥ (false/empty type)   | A type with zero variants and zero inhabitants. No expression can produce a `Never` value. `Never <: T` holds for every `T` (principle of explosion). |
| `Int`     | —                      | Signed integer                                                                                                                                        |
| `Float`   | —                      | Floating-point number                                                                                                                                 |
| `Bool`    | —                      | Boolean value: `true` / `false`                                                                                                                       |
| `Char`    | —                      | Unicode character                                                                                                                                     |
| `String`  | —                      | String                                                                                                                                                |

### 1.5 Identifiers

An identifier starts with a letter or underscore, and subsequent characters may be letters, digits,
or underscores. Identifiers are case-sensitive.

Special identifiers:

- `_` is used as a placeholder to indicate that a value is ignored.
- Identifiers beginning with an underscore denote private members.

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
> **The criterion is the content**: the `Dict` grammar requires at least one `String ':' Expr`.
> Since `{}` has no content to inspect, it takes the zero form of a block structure. A non-empty
> form is self-describing (`{ "k": v }` has a key-value pair → dictionary)—the same principle as
> `f = { 5 }` being an `Int` value rather than a function: **the type is determined by the
> content**.

> Sets have no literal grammar or runtime representation—when a set type is planned, its grammar
> will be completed by following the Dict pattern (std.set + HeapValue::Set). The destinations of
> List/Dict literals are determined by the contextual type annotation: a bare literal and a
> `List(T)` annotation both resolve to a growable list—the growable-list type surface has the single
> name `Vec(T)`, and a `List(T)` annotation is normalized by source name to the same type surface as
> `Vec(T)`; an `Array(T, N)` annotation applied directly to a literal resolves to a fixed-length
> array. Implicit List→Array conversion is forbidden.
>
> Array literal semantics:
>
> - The number of elements must equal N; otherwise, compilation fails with E1002. An empty literal
>   paired with a nonzero N is rejected as well.
> - Every element type must be compatible with T; otherwise, compilation fails with E1002.
> - N has the following grammatical forms: an integer literal (possibly negative), a constant name,
>   or a constant expression beginning with a reference to a compile-time value parameter and
>   continued with infix arithmetic (such as `2+3` or `N+1`). Its folded value participates in count
>   validation (`2+3` has the same form as `5`).
> - Parse-time rejection: floating-point/string seeds (E0010) and incomplete expressions (such as
>   `2+`, E0012); an identifier followed by `(` follows the constructor type path—a function call
>   cannot be used as a type-position argument (E1003).
> - When N is a symbolic constant (such as a function const parameter in `Array(Int, n)`), count
>   validation is deferred to the refinement type stage.
> - Nested array literals are rejected at compile time in v1
>   (`Array(Array(Int,2),2) = [[1,2],[3,4]]`); explicit layer-by-layer construction is required.
>   Recursive resolution is deferred to a later version.

#### 1.6.5 List Comprehensions

```
ListComp    ::= '[' Expr ( 'for' Identifier 'in' Expr ( 'if' Expr )? )+ ']'
```

> **#401 (implementation completion)**: `if` filters and multiple generator clauses are implemented
> as of this version. The previous grammar was written as `(',' Expr)* ('if' Expr)?`, with no
> implementation corresponding to it (neither comma-appended expressions nor multiple generators
> were supported), and the parser omitted the `if` filter entirely (after parsing the iterable, it
> expected `']'` directly and reported `E0010 Expected RBracket, found KwIf`). The semantics are now
> settled according to common industry practice: there must be one or more generator clauses,
> expanded as nested loops; each clause may carry at most one `if` filter, whose condition must be a
> `Bool` (a non-Bool reports `E1054`); the iterable/condition of a later clause may refer to
> iteration variables bound by earlier clauses.

> **Tightened behavior (migration record)**: the iteration-variable grammar was already
> `'for' Identifier 'in'`, but the old implementation parsed the pattern through the complete Pratt
> parser—after `'in'` was registered as an infix operator, `x` would swallow `in items` as a
> membership expression. After the fix, non-identifier patterns fail to parse directly and no longer
> fall back to `_` (silently swallowing the error). Affected code: forms such as
> `[x for (a, b) in pairs]` now report an error—this form never had defined behavior (the variable
> was always `_`), so tightening it is correct and incurs no semantic migration cost.

#### 1.6.6 Membership Tests

```
Membership  ::= Expr 'in' Expr
```

> `in` is a binary relational operator that returns `Bool`—`true` when matched and `false` when not
> matched, without reporting an error. The semantic distinction is: `[]` asserts existence and
> retrieves a value (failure reports an error), whereas `in` asks whether something exists (a miss
> is a normal `false`). Right-operand coverage: List / Array / Dict (key set) / Tuple / String
> (substring) / Range (interval). `in` is a first-class Horn predicate and serves as the basis for
> compile-time provable propositions during the refinement type stage. (Set is excluded from the
> right-operand list—sets have no runtime representation; see §1.6.4.)

### 1.7 Comments

```
// Single-line comment

/* Multi-line comment
   can span multiple lines */
```

### 1.8 Indentation Rules

Code must use four spaces for indentation. Tab characters are forbidden. This is a mandatory syntax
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

| Precedence | Operator                    | Associativity |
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

> **Unary prefix operators** (`!` `-` `+`) bind tightly: they are lower only than calls and member
> access, and higher than all binary operators. Therefore, `!a == b` ≡ `(!a) == b` (Zig-style
> semantics); `!` is a purely unary operation, does not participate in short-circuit control flow,
> and is orthogonal to the `and`/`or` keywords (which short-circuit; RFC-010 is the authoritative
> definition).

> **Range binding strength**: `..` has binding strengths (6, 7)—the left value 6 is lower than
> addition (7), while the right value 7 absorbs addition but not another `..` at the same level.
> Comparison before and after the change:
>
> | Expression   | Before the change (level 1, right-associative)                                                                        | After the change ((6,7), left-associative)                           |
> | ------------ | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------- |
> | `x in 1..10` | `x in 1..10` (the right operand of `in` has level 4, and `..` at level 1 cannot absorb it, so parsing actually fails) | `x in (1..10)`—the entire interval is the right operand of `in`      |
> | `0..n+2`     | `(0..n)+2` (right-associativity trap: the upper bound is consumed, and the `for` loop reports E3004 directly)         | `0..(n+2)`—the upper bound is an arithmetic expression               |
> | `a == b..c`  | `a == (b..c)` (`..` at level 1 < `==` at level 3, so it is naturally grouped as a whole)                              | `a == (b..c)`—**semantics unchanged**; `..` remains above comparison |
> | `1..2*3`     | `(1..2)*3`                                                                                                            | `1..(2*3)`—the upper bound is an arithmetic expression               |
> | `a..b..c`    | `a..(b..c)` (right-associative chained form, meaninglessly nesting one Range inside another)                          | `(a..b)..c`—**step form** (`c` is the step size)                     |
>
> Net effect: a compound upper bound such as `for i in 0..n+2` changes from "parses successfully but
> reports E3004" to "directly usable"; `x in 1..10` changes from "cannot be parsed" to "an interval
> check"; and `a..b..c` changes from "meaningless nesting" to a "step component". Level 6 falls
> between `+` (level 5) and `<<` (level 7), following mathematical convention: an interval is a
> tightly bound construct, so its upper bound is naturally a complete arithmetic expression.
>
> **Integer shifts**: `Int` is a signed 64-bit integer, and `>>` is an **arithmetic right shift**
> (the high bits are filled with the sign bit): `-8 >> 1 == -4` and `-1 >> 1 == -1`; `<<` is a left
> shift, with zero filling in the low bits. The shift amount is interpreted as a 32-bit unsigned
> number, and that value must be less than 64; otherwise, a runtime error with source location E6007
> is reported. Both negative shift amounts and ordinary `>= 64` shift amounts fail, and no silent
> modulo-64 behavior is applied. Overflow of the value itself (bits shifted out) is not an error.

### 2.3 Function Calls

```
FnCall      ::= Expr '(' ArgList? ')'
ArgList     ::= Expr (',' Expr)* (',' NamedArg)* | NamedArg (',' NamedArg)*
NamedArg    ::= Identifier '=' Expr
```

Named arguments use `name = value` (RFC-010 §Function Definitions, RFC-011 §Constructor Forms).
Positional arguments must precede named arguments; positionally specified parameters may appear in
any order among named arguments:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

add(3, 5)          // Positional
add(a = 3, b = 5)  // Named
add(b = 5, a = 3)  // Any order
add(3, b = 5)      // Mixed, with positional arguments first
```

An incorrect argument name reports **E1014**. A positional argument and a named argument targeting
the same parameter slot, or a positional argument appearing after a named argument, reports
**E1111**. Naming the same parameter more than once reports **E1015**. A mismatched argument count
reports **E1010** (see the error-code table in RFC-013).

**Unnamed parameters and named arguments**: signature parameter positions permit a bare type form
(`mk: (Int, Int) -> Int`). This is an **unnamed typed parameter**—the type constraint applies by
position, while the name belongs to the implementation (provided by the lambda header; see the
[shorthand rules in RFC-007](../../rfc/accepted/007-function-syntax-unification.md)) and is not part
of the contract. An unnamed parameter cannot be referenced by a named argument because it has no
name; it can only be passed positionally. To place a name in the contract, use
`mk: (a: Int, b: Int) -> Int`. A bare identifier must be a declared type; failure to resolve the
type reports an error (see [type-system §3.5](type-system.md#35-函数类型)).

**Conversely, named parameters put the name in the contract, and the declaration is authoritative**.
Parameter names in an implementation header (the parameter list after `=>`) are merely local names
within the body and are bound **by position**—in `f: (a: Int) -> Int = (b) => b`, the implementation
header uses `b`, but callers still write `f(a = 7)`. Type annotations in the implementation header
serve only for comparison, and a mismatch with the declaration reports **E1011**. If the
implementation header has more parameters than the declared runtime parameter slots, it reports
**E1112** (`f: () -> Int = (a: Int) => a`)—the declaration is authoritative in both cases. The
reverse case (the implementation specifies fewer parameters) does not report an error: the type
layer checks arity against the declaration, but a position omitted from the implementation header
has no runtime slot, and an argument landing there is discarded on the IR side (see the gap record
in [type-system §3.5](type-system.md#35-函数类型)).

### 2.4 Member Access

```
MemberAccess::= Expr '.' Identifier
```

### 2.5 Index Access

```
IndexAccess ::= Expr '[' Expr ']'
```

> **Three-layer semantics (RFC-011b)**: `a[i]` dispatches according to the type of `a`—① builtin
> containers (List/Vec/Array/Dict/Tuple) use a native indexing instruction (the fast path); ② user
> types that implement the `Index` interface dispatch to their `index` method
> (`Index(Grid, Int, Float)` instantiated in the type body, plus the `Grid.index` method); ③
> RFC-004's positional binding `f[0]` exists only in binding declarations and is not part of this
> grammar. For multidimensional indexing, the keys in `a[0, 1]` are packed as a tuple. Other types
> that do not implement `Index` are rejected at the type layer.

### 2.6 Type Casts

```
TypeCast    ::= Expr 'as' TypeExpr
```

> **Current implementation (an existing gap, not introduced in this version)**: the preceding text
> defines only the grammar and precedence (§2.4, level 2); the semantics have not yet been
> implemented. Independently verifiable facts: ① Parsing: the `KwAs` infix arm in
> `parser/pratt/led.rs:81` produces `ast::Expr::Cast`; ② Type checking:
> `typecheck/inference/expressions.rs:3847-3853` performs only a **silent re-annotation** for
> `Expr::Cast`—`let _ = self.infer_expr(expr)?;` discards the inner result and then directly returns
> the `target_type` `MonoType`; ③ The repository has **no** convertibility check and no
> corresponding diagnostic code (`util/diagnostic/codes/` has no cast entry); ④ `ir_gen` generates
> no instruction (in `middle/core/ir_gen.rs`, only `:5111` / `:5918` / `:9381` obtain the span and
> free variables of `Expr::Cast`—the first two are the span arms of `get_expr_span` / `expr_span`,
> and the third is `collect_free_vars_expr`; none of the three generates an instruction); ⑤
> Therefore, `x as Int` currently reports no error and produces no runtime conversion.

### 2.7 Conditional Expressions

```
IfExpr      ::= 'if' Expr Block ('else' 'if' Expr Block)* ('else' Block)?
```

### 2.8 Pattern Matching

```
MatchExpr    ::= 'match' Expr '{' MatchArm (ArmSeparator MatchArm)* '}'
MatchArm     ::= Pattern ('|' Pattern)* ('if' Expr)? '->' Expr
ArmSeparator ::= ',' | <newline>
Pattern     ::= Literal
              | Identifier
              | Wildcard
              | RangePattern
              | StructPattern
              | TuplePattern
              | EnumPattern
              | OrPattern
RangePattern ::= ('-')? Literal '..' ('-')? Literal   // Endpoints may have a negative sign prefix; negative values are normalized—see "Range Patterns" below
```

> **Arm arrows and separators**: arms use `->`; `=>` is used only for lambdas. Arms are separated by
> a newline or `,`—the same rule as the "newline or `;`" rule for statements
> ([RFC-038](../../rfc/accepted/038-statement-termination.md)).

> **Variant-set requirement for variant destructuring** (RFC-010b): `EnumPattern` (`ok(v)`,
> `some(x)`, etc., where variant names are adjudicated according to the scrutinee) requires the
> scrutinee type to be a **sum type with the relevant variant set present**. A variant set enters
> the checker only through a type definition or a `use` import—`Result`/`Option` are defined by
> `std.result`/`std.option`, and `use std.result` / `use std.option` must be used before them
> (whole-module and grouped `use std.{...}` forms have equal status); otherwise, variant
> destructuring reports E1002. Exhaustiveness checking uses the same source: a fallback arm is
> exempt from exhaustiveness; without one, the entire variant set is checked. The criteria for
> fallback patterns and complete variant coverage are defined in RFC-010b §Exhaustiveness and
> Reachability—`some(5)` covers only the value 5 and does not count toward coverage of the `some`
> variant.

> **Pattern bindings, or-patterns, and guards** (RFC-010b):
>
> - **Bindings**: a bare identifier in a pattern introduces a **new name**—it is neither a
>   comparison nor an assignment. The name is visible **within the arm**, shadows an outer variable
>   of the same name, and ceases to exist after the arm. The discriminant (such as `ok` in `ok(v)`)
>   is adjudicated by looking it up in the scrutinee's variant set; a bare name that is not found is
>   a binding.
> - **Or-patterns**: `p1 | p2` tries the alternatives in order; if a non-final alternative fails,
>   the next one is tried, and if the final alternative fails, control moves to the next arm. All
>   alternatives must bind **the same set of names**, or E1033 is reported; a binding with the same
>   name exists only once at the arm level, and the arm body necessarily reads the value written by
>   the matching alternative.
> - **Guards**: after a pattern matches, the `if` condition is evaluated, and pattern bindings are
>   visible to the condition; the condition must produce a `Bool`; if it is false, control moves to
>   the next arm. A guarded arm **does not count toward exhaustive coverage** (the guard may not
>   match), but a duplicate variant arm with a guard is reachable (it is a refinement of the
>   preceding arm).
> - **Diagnostics**: a missing branch reports E1030, an unreachable branch reports E1031, a
>   duplicate binding within the same pattern reports E1032, inconsistent or-pattern bindings report
>   E1033, and a missing field in a struct pattern reports E1034; see the
>   [error-code reference](../error-code/E1xxx.md) for the code table and messages.
>
> **Range patterns** (issue #405): `lo..hi` is a **closed-interval test**—over the Int domain,
> `x matches lo..hi ⟺ lo <= x <= hi`, so both 80 and 89 match `80..89`. Endpoints must be **integer
> literals** (a negative sign prefix is normalized to a negative value, such as `-5..-1`); other
> literal types (Float/Bool/String/Char) are syntactically valid but rejected by the type checker
> (E1002; Float ranges are not supported in the first version). Identifier endpoints in pattern
> position are binding names with no matching semantics, and the syntax layer rejects them (E0010).
> When both endpoints are decidable at compile time, a reversed range (`lo > hi`) is empty, never
> matches, and is reported as unreachable (E1031); a repeated range arm with identical endpoints
> also reports E1031.
>
> Exhaustiveness interaction: range patterns are the same kind as literal patterns—**checked,
> partially covering, and non-fallback**. Because the Int domain is open, a range arm cannot be
> exhaustive, and a match containing a range arm still requires a wildcard/identifier arm as a
> fallback (E1030); range arms may appear as or-pattern alternatives and may have guards (a failed
> guard moves to the next arm, consistent with the existing guard rules).
>
> **Separation from the semantics of Range expressions in §2.12**: `lo..hi` in pattern position does
> not construct a Range value; it only performs branch selection, with endpoints interpreted as a
> closed interval. In expression position, `a..b` (`for` iteration, `in` interval checks, and Range
> as a first-class value) remains left-closed and right-open. The two `..` semantics are
> intentionally separate: pattern position uses a test predicate over a discrete value domain,
> whereas expression position uses the constructor notation for an iteration sequence.

### 2.9 Block Expressions

```
Block       ::= '{' Stmt* Expr? '}'
```

> **Statement termination rules**: separation and newline behavior between statements (`;` as an
> explicit separator, newline termination, continuation exceptions, and line-leading `(`/`[` never
> being merged) are defined in [RFC-038](../../rfc/accepted/038-statement-termination.md);
> **adjacent statements without a separator are a syntax error**. The same rule (a newline or an
> explicit separator) applies to match arms (see §2.8).

#### 2.9.1 The Three Forms of `{`

In expression position, `{` has exactly three interpretations, determined once by its **content**:

| Form                   | Notation          | Type                 | Example          |
| ---------------------- | ----------------- | -------------------- | ---------------- |
| **Empty block**        | `{}`              | `Void`               | `x: Void = {}`   |
| **Dictionary literal** | `{ "k": v, ... }` | `Dict(K, V)`         | `d = { "a": 1 }` |
| **Block**              | `{ Stmt* Expr? }` | Tail-expression type | `y = { 1 + 1 }`  |

**Decision order**:

1. `{}` (no content) → **empty block**, value `Void`
2. The first element is a `String ':' Expr` key-value pair → **dictionary literal**
3. Otherwise → **block**, with its value determined by the tail expression

> **Why `{}` is not an empty dictionary**: the "emptiness" of an empty dictionary cannot describe
> itself (it could be either `Dict(K, V)` or an empty block), and the dictionary grammar
> [§1.6.4](#_1-6-4-collections) requires at least one key-value pair. When there is no content to
> inspect, it takes the zero form of the block structure: this is consistent with `unsafe {}` /
> `spawn {}` and introduces no special case. Use `dict.new()` for an empty dictionary.
>
> **Why functions need annotations**: `f = { stmt }` is a **value** (the tail-expression type), not
> a function. To define a function, specify an Fn annotation: `f: () -> Int = { 5 }`. This follows
> the same principle as dictionaries: **the type is determined by the content**, not by whether an
> annotation is present. (See Appendix D of
> [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).)

**Unified semantics**: the values of all `{}` blocks are determined by the **tail expression**, and
`return` is a non-local exit of type `Never`.

| Block Type    | Value Exit      | Empty Block `{}` |
| ------------- | --------------- | ---------------- |
| Ordinary `{}` | Tail expression | `Void`           |
| `unsafe {}`   | Tail expression | `Void`           |
| `spawn {}`    | Tail expression | `Void`           |

**Core principles** (see [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md) for
details):

- **A block's value = its tail expression** (the final expression), with one exit and no exceptions.
- When the final element is an **assignment statement**, the block's value is `Void`; to obtain
  `Void`, write `Void` explicitly.
- **`return` exits the nearest function boundary** (passing through all blocks rather than
  "returning to the block") and has type `Never`; `Never <: T`

> holds for every type (principle of explosion), so it may appear in any return-type position. A
> module initialization layer (the Script top level) has no function boundary, so `return` is
> rejected at compile time there (`E1109`; see §3.11).

- The expression form `= expr` directly yields its value.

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

// return: passes through blocks and exits the function
f: (n: Int) -> Int = {
    if n < 0 {
        return 0     // Exits both the if and the function body
    }
    n * 2            // Tail expression
}
```

#### Is `name = { ... }` a Function or a Block Value?

`name = { ... }` can mean either a function definition (RFC-007's "empty-parameter simplest form")
or a block-value binding. The decision is based on **annotation first, function by default**
(RFC-010a Appendix D):

| Case                                  | Result          | Example                            |
| ------------------------------------- | --------------- | ---------------------------------- |
| The value is a Lambda (`=>`)          | Function        | `f = () => 5` → `f()` = 5          |
| The annotation is a function type     | Function        | `f: () -> Int = { 5 }` → `f()` = 5 |
| The annotation is a non-function type | **Block value** | `x: Int = { 5 }` → `x` = 5         |
| No annotation                         | Function        | `f = { 5 }` → `f()` = 5            |

**An annotation is a type**: `x: Int = ...` declares `x` to be an `Int`, so `{ ... }` evaluates to
an `Int`; `f: () -> Int = ...` declares `f` to be a function, so `{ ... }` is a function body.

To evaluate `{ ... }` immediately, **simply specify the target type** (no new syntax is needed):

```yaoxiang
// Block value: evaluated immediately
x: Int = {
    y = 5
    y            // x = 5
}

// Function: defaults to no annotation
f = { 5 }        // f() = 5
```

#### Nested Function Types: Currying or Returning a Function?

There are two ways to read a nested function type on the right side of `->`, distinguished by
**parentheses** (RFC-004):

| Notation                        | Meaning                | Invocation                |
| ------------------------------- | ---------------------- | ------------------------- |
| `(a: Int) -> (b: Int) -> Int`   | **Curried**            | `f(1)(2)`                 |
| `(a: Int) -> ((b: Int) -> Int)` | **Returns a function** | `g(1)` returns a function |

The basis is: **an annotation is a type**. `g: (a: Int) -> ((b: Int) -> Int)` declares that
`g(1) : (b: Int) -> Int`, so `g(1)` must **be** that function, rather than "the next parameter
segment".

```yaoxiang
// Currying: supply the two parameter segments in layers
add: (a: Int) -> (b: Int) -> Int = { a + b }
add(1)(2)        // → 3

// Returning a function: the outer segment returns the function
adder: (n: Int) -> ((x: Int) -> Int) = (x) => x + n
adder(10)(5)     // → 15
h = adder(10)    // The returned function can be stored in a variable or passed around
```

An unparenthesized nested `Fn` is always curried (including RFC-011's type-parameter form):

```yaoxiang
identity: (T: Type) -> (x: T) -> T = (x) => x   // Curried
identity(5)      // → 5
```

**Type checking**: parentheses declare the return type, and the body must produce that type.
`f: () -> (() -> Int) = { 7 }` is an error—the expected type is `() -> Int`, but the actual type is
`Int` (E1002).

### 2.10 Lambda Expressions

```
Lambda      ::= '(' ParamList? ')' '=>' Expr
            |  '(' ParamList? ')' '=>' Block
            |  Identifier '=>' Expr

裸单参形态（`Identifier '=>' Expr`）只允许**单个标识符、不带类型注解**；多参或带注解一律用括号式。
```

The parameters in a lambda header must be **named**: the name is the only way to refer to a
parameter within the body. A bare type item belongs only to the signature position, while the name
is supplied by the lambda header—see [type-system §3.5](type-system.md#35-函数类型) for the two
signature parameter forms and name ownership.

### 2.11 Error Propagation Operator

```
ErrorPropagate ::= Expr '?'
```

The `?` operator is a postfix operator with the same precedence as `.`. For the `Result(T, E)` type:

- With `Ok(v)`, it extracts the value `v` and continues execution.
- With `Err(e)`, it propagates the error upward (`return Err(e)`).

```yaoxiang
process: (data: Data) -> Result(Data, Error) = {
    validated = validate(data)?     // Extracts the value on success; propagates on failure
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

// Range is a value: it can be bound, passed, and used for membership tests
r = 1..10
assert.assert(5 in r, "membership")
for i in r { print(i) }

// Step form (third component, default 1)
for i in 0..10..2 { print(i) }  // 0, 2, 4, 6, 8
for i in 10..0..(-2) { print(i) }  // 10, 8, 6, 4, 2
```

> **Step semantics**: in `a..b..c`, `c` is the step size. The literal `c = 0` is rejected at compile
> time; a dynamic `c` undergoes a zero check at runtime (E6001 family; it will be promoted to Result
> once the error system is implemented). `c < 0` is valid, and the direction of the interval
> reverses with the sign (`10..0..(-2)` counts downward).
>
> **Separation in pattern position**: a match range pattern `lo..hi` (§2.8) does not construct a
> Range value; its endpoint semantics are closed-interval selection. The expression-position `a..b`
> in this section remains left-closed and right-open.

### 2.13 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

`ref` creates shared ownership. The compiler automatically selects Rc (single-task) or Arc
(cross-task), and users need not be concerned with implementation details.

```yaoxiang
data = ref heavy_data
spawn { use(data) }   // Cross-task: the compiler automatically selects Arc
```

### 2.14 unsafe Expressions

```
UnsafeExpr  ::= 'unsafe' Block
```

An `unsafe` block is used to define opaque types and manipulate raw pointers. Use `return` to return
the type definition to the enclosing scope.

**Semantics**:

- Types and raw-pointer operations are allowed in `unsafe {}`.
- A returned type is available outside `unsafe {}`.
- Accessing the fields of the type requires unsafe permission.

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

### 2.15 Scopes

**Basic rules**:

- Every `{}` block creates a scope.
- An inner scope can access variables in outer scopes.
- An outer scope cannot access variables in an inner scope.
- Variable declarations follow the "assignment-first" principle.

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

**Variable declaration and shadowing**:

- `x = value`: searches outward through the scope chain for x, assigning it if found and otherwise
  declaring it anew.
- `mut x = value`: an explicit new mutable declaration, prohibited from having the same name as an
  outer binding.
- Any name may be declared only once within the same scope.

> **Detailed definition**: see the [Module System Specification](modules.md#第四章作用域) for the
> complete scope rules and the mechanisms for variable declaration and shadowing.

---

## Chapter 3: Statements

### 3.1 Statement Classification

```
StmtList    ::= Stmt (StmtSep Stmt)*
StmtSep     ::= ';' | <newline>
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

The elements of the right-hand value are bound to the patterns by position; a bare identifier in a
pattern introduces a **new name** (by the same rule as match patterns), rather than performing a
comparison or assigning to an existing name. The right-hand value's arity must match the arity of
the destructuring pattern.

```yaoxiang
(a, b) = (1, 2)
```

### 3.3 return Statements

```
ReturnStmt  ::= 'return' Expr?
```

**Semantics**: `return` is a **non-local exit** that exits the nearest **function boundary**
(passing through all blocks—including `if` / `while` / `for` / `match` / bare blocks / `spawn` /
`unsafe`) and passes its value to the caller. It does **not** "return to the block".

**Type**: `return e : Never` (`e : T`). `Never <: T'` holds for every `T'` (principle of explosion;
see [type-system §2.2](type-system.md)), so `return` may appear in any return-type position without
requiring an additional constraint.

**Relationship with block evaluation**: a block's value is always the **tail expression** (see
§2.9). As a block, `{ return n }` has the value `n` and type `Never`; at the same time, `return`
exits the function. **Both facts hold simultaneously**, coexisting by virtue of the principle of
explosion.

`return` and tail expressions together provide "early return" behavior, without requiring a special
rule for `return` to target functions—see
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1          // Exits the if and the function (type Never)
    }
    n * factorial(n - 1)  // Tail expression = the block's value
}
```

### 3.4 break Statements

```
BreakStmt   ::= 'break'
```

**Semantics**: immediately terminates the innermost enclosing `while`/`for` loop, transferring
control to after that loop body.

- **Exits only the nearest level**: `break` always applies to the innermost loop containing it. When
  multiple nested loop levels must be exited, extract the inner loop into a function and use
  `return`, or use a flag (break/continue do not carry labels; if loop labels are introduced in the
  future, they will follow the loop-declaration-side syntax and RFC process, to be adjudicated
  together with the proof pipeline's multi-exit design).
- **Limited to loop bodies**: `break` may appear only inside a `while`/`for` loop body (including
  nested blocks/if/match statements within the body); use outside a loop is a compile-time error
  (E1102 `'break' outside of a loop`).
- **Does not affect termination proofs**: `break` does not participate in termination arguments—it
  provides neither a measure nor a decreasing step; the loop's termination obligation is independent
  of `break` and is triggered by refinement types (see
  [type-system §8.5](type-system.md#85-terminates终止测度谓词)).
- **Borrowing semantics**: the control-flow edge of a break participates in the structural cutting
  performed by the RFC-009a reverse-BFS liveness analysis (iterations exited by the break do not
  participate in back-edge liveness derivation).

```yaoxiang
mut i = 0
while i < 10 {
    i = i + 1
    if i == 3 {
        break              // Control transfers to after the loop, with i == 3
    }
}

// Nested loops: break exits only the inner loop
while j < 3 {
    while k < 10 {
        if k == 2 { break }    // Terminates only the inner loop
    }
    j = j + 1                  // Executed here on every outer iteration
}
```

### 3.5 continue Statements

```
ContinueStmt::= 'continue'
```

**Semantics**: skips the remaining statements in the current iteration and proceeds directly to the
next iteration of the innermost enclosing loop—for `while`, it returns to re-evaluating the
condition; for `for`, it takes the next element.

- **Applies only to the nearest level**: same as `break`, with no labels.
- **Limited to loop bodies**: use outside a loop is a compile-time error (E1102).

```yaoxiang
mut sum = 0
mut n = 0
while n < 5 {
    n = n + 1
    if n == 3 {
        continue           // Skips the addition below; n == 3 is not included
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

#### 3.9.1 Semantics: Each Iteration Binds a New Value

YaoXiang's for-loop semantics differ from those of traditional languages: **each iteration binds a
new value rather than modifying the same variable**.

```yaoxiang
// Example: for i in 1..5
for i in 1..5 {
    print(i)
}
```

**Execution process**:

| Iteration | Behavior of the Loop Variable                                                                      |
| --------- | -------------------------------------------------------------------------------------------------- |
| 1st       | Creates a new binding `i = 1`, executes the body, and prints 1                                     |
| 2nd       | Creates a new binding `i = 2` (the previous binding is destroyed), executes the body, and prints 2 |
| 3rd       | Creates a new binding `i = 3`, executes the body, and prints 3                                     |
| 4th       | Creates a new binding `i = 4`, executes the body, and prints 4                                     |
| End       | The body ends and the binding is destroyed                                                         |

**Key point**: after each iteration ends, the binding created during that iteration is destroyed.
The next iteration uses an entirely new binding, unrelated to the binding from the previous
iteration.

#### 3.9.2 Difference Between for and for mut

| Syntax              | Loop Variable Mutability | Description                                     |
| ------------------- | ------------------------ | ----------------------------------------------- |
| `for i in 1..5`     | Immutable                | The binding cannot be modified in the loop body |
| `for mut i in 1..5` | Mutable                  | The binding may be modified in the loop body    |

```yaoxiang
// Valid: each iteration binds a new value, so no modification is needed
for i in 1..5 {
    print(i)  // Reads the value of i
}

// Error: an immutable binding cannot be modified
for i in 1..5 {
    i = i + 1  // Error: cannot modify an immutable binding
}

// Valid: use for mut to permit modifying the binding
for mut i in 1..5 {
    i = i + 1  // Modification is permitted
}
```

#### 3.9.3 Shadowing Checks

YaoXiang prohibits variable shadowing. A for-loop variable cannot have the same name as a variable
in an outer scope:

```yaoxiang
// Error: i has already been declared in the outer scope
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

This rule applies to all code blocks. See [4.3 Shadowing Rules](modules.md#43-遮蔽规则) for details.

#### 3.9.4 Comparison with Other Languages

| Language | for-Loop Variable Semantics                                  |
| -------- | ------------------------------------------------------------ |
| YaoXiang | Binds a new value on every iteration                         |
| Rust     | Modifies the same variable (requires `mut`)                  |
| Python   | Modifies the same variable (does not require `mut`)          |
| C/C++    | Modifies the same variable (requires a pointer or reference) |

**Design rationale**: YaoXiang adopts binding semantics because:

1. **It better matches natural semantics.** In natural language, "for each element x in a set" means
   that each x is an independent individual. YaoXiang's `for i in 1..5` reads as "for each i from 1
   through 5"; the i in each iteration is an entirely new binding, which is consistent with human
   intuition.

2. **It prevents accidental mutation.** The default immutable binding semantics mean that the loop
   variable cannot be accidentally modified within the loop body. There is no need to worry about
   accidentally writing `i = ...` somewhere in a complex loop body and creating a difficult-to-trace
   bug.

3. **High-performance solutions remain readily available.** When reuse of a variable between
   iterations is genuinely needed (for example, an accumulator or cache), use a `for mut`
   declaration to switch to mutable binding semantics. This is clearer than implicit shared
   state—the intent is expressed explicitly through syntax rather than hidden in runtime behavior.

### 3.10 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' Expr (',' Expr)* '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' 'mut'? Identifier 'in' Expr '{' Expr '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
```

**spawn block**: explicitly declares a concurrency region in which expressions within the block
execute concurrently.

```yaoxiang
(result_a, result_b) = spawn {
    parse(fetch("url1")),
    parse(fetch("url2"))
}
```

**spawn loop**: a data-parallel loop.

```yaoxiang
results = spawn for item in items {
    process(item)
}
```

**A spawn block captures outer variables** (RFC-024 §2.3, value-capture semantics):

- When the block body references an outer variable, it uses **Move value capture**: the value is
  snapshotted into the closure environment at the spawn creation point, and the block body reads it
  through the environment (LoadUpvalue).
- **Primitives** (Int/Float/Bool/Char) have their values copied, leaving the outer variable
  unaffected.
- **Handle types** (Struct/String/List, etc.) are snapshotted by copying the handle and sharing the
  underlying object; in the Embedded runtime (the default), the same thread and heap are used, so
  the handle remains valid.
- Sharing between multiple tasks requires an explicit `ref` (§2.13; the compiler automatically
  selects Rc/Arc).
- A `return` within the block captures referenced outer variables in the same way.

```yaoxiang
t1 = 1 + 1
t2 = 2 + 2
result = spawn {
    return t1 + t2    // t1/t2 are captured by value; result == 6
}
```

---

### 3.11 Program Entry and Top-Level Statements

From the compiler's perspective, a source file has two possible roles, **determined by whether
`yaoxiang.toml` exists**:

| Role       | Determination                                       | Program Body                                                                        |
| ---------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Script** | A single file run directly, with no `yaoxiang.toml` | **Top-level statements** (executed in written order); `main` is an ordinary binding |
| **Bin**    | `yaoxiang.toml` exists                              | **The `main` function**; top-level executable statements are forbidden              |

#### Script: Top-Level Statements Are the Program

Without a manifest, the file is a "script", and **top-level statements execute in written order**
(the complete **top-level binding initialization** runs first; see
"[Top-Level Binding Initialization](#top-level-binding-initialization)" below):

```yaoxiang
use std.io
io.println("hello")          // Executes directly
x: Int = { 42 }              // Top-level binding: initialized at runtime
io.println(x)                // 42
```

In this mode, `main` is **not special**—it is merely an ordinary binding. To run `main`, it must be
called explicitly:

```yaoxiang
use std.io
main: () -> Void = { io.println("only runs if called") }

main()                       // ← This line must be written
```

> **Why `main` is not called automatically**: top-level statements are already the program body. If
> `main` were also invoked implicitly, a script that explicitly writes `main()` would execute twice.
> The two rules cannot coexist, so Script mode has only one execution entry point: its top-level
> statements.

The top level likewise **must not use `return`**: the Script top level is a module initialization
layer with no function boundary to exit (RFC-010a rule ②). Compilation reports `E1109`, rather than
silently terminating initialization at runtime and skipping the remaining top-level statements. To
end a section of top-level logic early, place it in a function and control it at the call site.

#### Bin: `main` Is the Entry Point

When a manifest is present, the file is an "executable target", and:

- It must define a **binding** named `main`, whose value may be either a value or a function (#388
  established that entry-point detection is based on binding existence—a function is already a
  value, and the two merely differ in evaluation strategy): a function main is called with zero
  arguments at entry; a value main is evaluated during initialization and therefore executes.
- Executable statements are forbidden at the top level—the program body is `main`.

```yaoxiang
main: () -> Void = {
    print("hello")
}
```

A value main is equally valid—it is evaluated during initialization and therefore executes within
the initialization sequence (following the global-binding topological order, with independent
bindings ordered by source order):

```yaoxiang
main = {
    print("hello")
}
```

A missing `main` is a compile-time error (without `main`, all functions are unreachable). An
uncallable value main (such as `main: Int = 5`) is valid but has no observable effect—analogous to
Rust's empty `fn main() {}`.

> **Library files**: a file imported by another file through `use`, or referenced by `[lib].path` /
> `[exports]`, does not require `main`—it is not a program entry point.

#### Top-Level Binding Initialization

The initialization values of top-level bindings **are evaluated at runtime** and are not required to
be compile-time constants:

```yaoxiang
answer: Int = { 42 }              // Block value
inc: (Int) -> Int = (x) => x + 1
computed: Int = inc(41)           // Function call
```

Initialization executes in **dependency order**, independently of written order (dependencies are
initialized first; bindings without dependencies are initialized in declaration order):

```yaoxiang
derived: Int = base * 3           // References base, which is declared later
base: Int = 7                     // Initialized first (topological sort)
```

Furthermore, **all binding initialization precedes the execution of top-level statements**—side
effects in binding initializers occur before any top-level statement, regardless of how the two are
interleaved in the source:

```yaoxiang
print("a")                        // Executes later
x = { print("b") }                // Executes first (all bindings are initialized first)
print("c")                        // Output order: b, a, c
```

Cyclic dependencies are compile-time errors (the names in the cycle are listed):

```yaoxiang
a: Int = b + 1
b: Int = a + 1                    // Error: a → b → a
```

> **Design basis**: RFC-029f (file-role model), RFC-010a Appendix D (block-binding adjudication).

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
entirely under RFC-029g and reverted to an ordinary identifier. The literal reserved words `true` /
`false` / `void` are described in §1.4.1, and the meta-type name `Type` and builtin type names
`Void` / `Never` / `Int` / `Float` / `Bool` / `Char` / `String` are described in §1.4.3.

### A.1 Control Flow

```
if Expr Block (else if Expr Block)* (else Block)?
match Expr { MatchArm+ }
while Expr Block
for 'mut'? Identifier 'in' Expr Block
break | continue          // Only inside loop bodies (§3.4 / §3.5)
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

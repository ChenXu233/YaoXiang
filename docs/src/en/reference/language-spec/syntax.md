# Syntax Specification

This document defines the syntax specification of the YaoXiang programming language, including its
lexical structure, grammar rules, and operator precedence.

---

## Chapter 1: Lexical Structure

### 1.1 Source Files

YaoXiang source files must use UTF-8 encoding. Source files conventionally use the `.yx` extension.

### 1.2 Lexical Token Categories

| Category   | Description                        | Examples                  |
| ---------- | ---------------------------------- | ------------------------- |
| Identifier | Starts with a letter or underscore | `x`, `_private`, `my_var` |
| Keyword    | Predefined reserved word           | `use`, `mut`, `and`       |
| Literal    | Fixed value                        | `42`, `"hello"`, `true`   |
| Operator   | Operator symbol                    | `+`, `-`, `*`, `/`        |
| Delimiter  | Syntactic delimiter                | `(`, `)`, `{`, `}`, `,`   |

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
`or`, see levels 10–11 in §2.2). Unary negation is the symbol `!`, which is orthogonal to them.

These keywords have special meanings in every context and cannot be used as identifiers.

> **`type` is no longer a keyword** (RFC-010): use the `Name: Type = { ... }` notation to define a
> type. Both `keyword_from_str` and the head of the `TokenKind` enum
> (`src/frontend/core/lexer/tokens.rs`) are annotated with “RFC-010: 'type' keyword removed”.
>
> **`pub` is no longer a keyword** (RFC-029g, accepted 2026-10-02): the language has no visibility
> mechanism. `pub` has been removed as a whole from lexing, the AST, type checking, dead-code
> exemptions, the formatter, and the LSP
> ([RFC-029g](../../rfc/accepted/029g-remove-pub-and-auto-bind.md)). It is now merely an ordinary
> identifier—the old form `pub x = 1` reports undefined name E1001. All top-level bindings are
> importable by default, and modifiers make no difference to visibility
> ([RFC-029](../../rfc/accepted/029-module-semantics.md)).

### 1.4 Reserved Words

YaoXiang’s “reserved words” are divided into three layers, recognized at different stages by the
parser and type checker:

#### 1.4.1 Literal Reserved Words

These literal identifiers have dedicated tokens in the parser and cannot be used as ordinary
identifiers:

| Identifier | Owning Type | Description                                                                                                   |
| ---------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `true`     | Bool        | Boolean true value                                                                                            |
| `false`    | Bool        | Boolean false value                                                                                           |
| `void`     | Void        | Void literal (Unit value). Lowercase `void` is a value literal; uppercase `Void` is a type name (see §1.4.3). |

> **`Type` is not in this layer**: it does **not** have a dedicated `TokenKind` (it is absent from
> the `TokenKind` enum in `src/frontend/core/lexer/tokens.rs`, and `keyword_from_str` has no
> corresponding branch). The parser treats it as an ordinary identifier, and the type checker
> recognizes it as a metatype in type positions. Therefore, in expression positions, `Type` may be
> shadowed by a local binding. It is a **metatype name**, not a keyword.

#### 1.4.2 Variant Names

Variant names are recognized by the parser in **pattern** contexts (bare names are adjudicated
according to the scrutinee type’s variant set, see §2.8). In **expression** contexts, constructing a
variant requires a type qualification—`Result(Int, String).ok(5)`, `Option(T).some(v)`,
`Color.green()` (RFC-010 record types and types: variant constructors are function-typed fields in
type definitions, and a bare name such as `ok(5)` is not a constructor call).

| Variant Name | Owning Type | Description                       |
| ------------ | ----------- | --------------------------------- |
| `some(T)`    | Option      | Option value variant construction |
| `ok(T)`      | Result      | Result success variant            |
| `err(E)`     | Result      | Result error variant              |

#### 1.4.3 Built-in Type Names

The following type names are pre-registered by the type checker and may be used in type positions
without an import. The parser treats them as ordinary identifiers—they are **not reserved words and
may be shadowed by local bindings (not recommended)**.

| Type Name | Logical Counterpart  | Description                                                                                                                                           |
| --------- | -------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`    | ⊤ (true/Unit)        | Zero-field product type with exactly one inhabitant (the `void` literal; see §1.4.1)                                                                  |
| `Never`   | ⊥ (false/empty type) | A type with zero variants and zero inhabitants. No expression can produce a `Never` value. `Never <: T` holds for every `T` (principle of explosion). |
| `Int`     | —                    | Signed integer                                                                                                                                        |
| `Float`   | —                    | Floating-point number                                                                                                                                 |
| `Bool`    | —                    | Boolean value: `true` / `false`                                                                                                                       |
| `Char`    | —                    | Unicode character                                                                                                                                     |
| `String`  | —                    | String                                                                                                                                                |

### 1.5 Identifiers

Identifiers start with a letter or underscore; subsequent characters may be letters, digits, or
underscores. Identifiers are case-sensitive.

Special identifiers:

- `_` is used as a placeholder and indicates that a value should be ignored.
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
Array       ::= '[' Expr (',' Expr)* ']'   // When the target type annotation is Array(T, N), the literal resolves to a fixed-length array
```

> **Dictionary literals require at least one key-value pair**: `{}` is **not** an empty
> dictionary—it is an empty block (value `Void`; see [§2.9](#_2-9-block-expressions)). Use the
> constructor `dict.new()` for an empty dictionary:
>
> ```yaoxiang
> empty = dict.new()                  // ✅ Empty dictionary
> d = { "a": 1 }                       // ✅ Dictionary literal
> wrong = {}                           // ❌ Not a dictionary; an empty block (Void)
> ```
>
> **The criterion is the content**: the `Dict` grammar requires at least one `String ':' Expr`;
> because `{}` has no content on which to base a decision, it takes the zero form of the block
> structure. The non-empty form is self-describing through its content (`{ "k": v }` has a key-value
> pair → dictionary). This is analogous to `f = { 5 }` being an `Int` value rather than a function:
> **the content determines the type**.

> Set has no literal grammar and no runtime representation—when the set type is planned, it will be
> completed following the Dict pattern (std.set + HeapValue::Set). The concrete type to which a
> List/Dict literal resolves is determined by the contextual type annotation: a bare literal and a
> `List(T)` annotation both resolve to a growable list—the growable-list type has the single name
> `Vec(T)`, and a `List(T)` annotation is normalized by source name to the same type as `Vec(T)`; an
> `Array(T, N)` annotation applied directly to a literal resolves to a fixed-length array. Implicit
> List→Array conversions are prohibited.
>
> Array literal semantics:
>
> - The number of elements must equal N; otherwise, compilation fails with E1002. An empty literal
>   with a nonzero N is likewise rejected
> - Every element type must be compatible with T; otherwise, compilation fails with E1002
> - Grammar forms of N: an integer literal (possibly negative), a constant name, or a constant
>   expression beginning with a reference to a compile-time value parameter and continued with infix
>   arithmetic (such as `2+3` or `N+1`). The folded value participates in count validation (`2+3`
>   has the same form as `5`)
> - Parse-time rejection: floating-point/string seeds (E0010) and incomplete expressions (such as
>   `2+`, E0012); an identifier followed by `(` follows the constructor type path—a function call
>   cannot be used as a type-position argument (E1003)
> - When N is a symbolic constant (such as a function `const` parameter in `Array(Int, n)`), count
>   validation is deferred to the refinement type phase
> - In v1, nested array literals (such as `Array(Array(Int,2),2) = [[1,2],[3,4]]`) are rejected at
>   compile time and must be constructed explicitly layer by layer; recursive resolution is deferred
>   to a later version

#### 1.6.5 List Comprehensions

```
ListComp    ::= '[' Expr ( 'for' Identifier 'in' Expr ( 'if' Expr )? )+ ']'
```

> **#401 (implementation completion)**: `if` filters and multiple generator clauses are implemented
> as of this version. The previous grammar was written as `(',' Expr)* ('if' Expr)?`, despite having
> no implementation corresponding to it (neither comma-appended expressions nor multiple generators
> were supported), and the parser omitted `if` filters entirely (after parsing the iterable, it
> directly expected `']'`, reporting `E0010 Expected RBracket, found KwIf`). The semantics now
> follow common industry practice: there must be one or more generator clauses, expanded as nested
> loops; each clause may carry at most one `if` filter, whose condition must be a `Bool` (a non-Bool
> condition reports `E1054`); the iterable or condition of a later clause may reference iteration
> variables bound by earlier clauses.

> **Stricter behavior (migration record)**: the iteration variable grammar was already
> `'for' Identifier 'in'`, but the old implementation parsed the pattern using the full Pratt
> parser—after `'in'` was registered as an infix operator, `x` would consume `in items` as a
> membership expression. After the fix, a non-identifier pattern fails to parse directly instead of
> falling back to `_` (silently swallowing the error). Impact: forms such as
> `[x for (a, b) in pairs]`, which could previously be parsed, now report an error. This form never
> had defined behavior (the variable was always `_`), so tightening it is correct and entails no
> semantic migration cost.

#### 1.6.6 Membership Tests

```
Membership  ::= Expr 'in' Expr
```

> `in` is a binary relation operator that returns `Bool`—`true` on a match and `false` otherwise,
> without reporting an error. The semantics are distinct: `[]` asserts that an element exists and
> retrieves it (and fails if it does not), while `in` asks whether an element exists (a miss is a
> normal `false`). Right-hand operand coverage: List / Array / Dict (key set) / Tuple / String
> (substring) / Range (interval). `in` is a first-class HORN predicate and serves as the basis for
> compile-time provable propositions during the refinement type phase. (Set is excluded from the
> right-hand operand list—Set has no runtime representation; see §1.6.4.)

### 1.7 Comments

```
// Single-line comment

/* Multiline comment
   can span multiple lines */
```

### 1.8 Indentation Rules

Code must use four spaces for indentation; Tab characters are prohibited. This is a mandatory syntax
rule.

---

## Chapter 2: Grammar Rules

### 2.1 Expression Categories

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
| 1          | `()` `[]` `.` `?`           | Left-to-right |
| 2          | `as`                        | Left-to-right |
| 3          | Unary prefix `!` `-` `+`    | Right-to-left |
| 4          | `*` `/` `%`                 | Left-to-right |
| 5          | `+` `-`                     | Left-to-right |
| 6          | `..`                        | Left-to-right |
| 7          | `<<` `>>`                   | Left-to-right |
| 8          | `&` `\|` `^`                | Left-to-right |
| 9          | `==` `!=` `<` `>` `<=` `>=` | Left-to-right |
| 10         | `and`                       | Left-to-right |
| 11         | `or`                        | Left-to-right |
| 12         | `if...else`                 | Right-to-left |
| 13         | `=` `+=` `-=` `*=` `/=`     | Right-to-left |

> **Unary prefix operators** (`!` `-` `+`) bind tightly: they have lower precedence only than calls
> and member access, and higher precedence than every binary operator. Therefore, `!a == b` ≡
> `(!a) == b` (Zig-style semantics). `!` is a purely unary operation, does not participate in
> short-circuit control flow, and is orthogonal to the `and`/`or` keywords (which short-circuit)
> (RFC-010 is the authoritative definition).

> **Range binding strength**: `..` has binding strength (6, 7)—the left value 6 is lower than
> addition (7), and the right value 7 consumes addition but not another same-level `..`. Before and
> after the change:
>
> | Expression   | Before (level 1, right-associative)                                                                                         | After ((6,7), left-associative)                                                         |
> | ------------ | --------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
> | `x in 1..10` | `x in 1..10` (the right operand of `in` is at level 4, and level-1 `..` cannot consume it, so it cannot actually be parsed) | `x in (1..10)`—the entire interval is the right operand of `in`                         |
> | `0..n+2`     | `(0..n)+2` (right-associativity trap: the upper bound is swallowed, and the `for` loop immediately reports E3004)           | `0..(n+2)`—the upper bound is an arithmetic expression                                  |
> | `a == b..c`  | `a == (b..c)` (level-1 `..` < level-3 `==`, so it is naturally grouped as a whole)                                          | `a == (b..c)`—**semantics unchanged**; `..` still has higher precedence than comparison |
> | `1..2*3`     | `(1..2)*3`                                                                                                                  | `1..(2*3)`—the upper bound is an arithmetic expression                                  |
> | `a..b..c`    | `a..(b..c)` (right-associative chained form, with meaningless nested Ranges)                                                | `(a..b)..c`—**step form** (`c` is the step size)                                        |
>
> Net effect: a compound upper bound such as `for i in 0..n+2` changes from “parses successfully but
> reports E3004” to “directly usable”; `x in 1..10` changes from “cannot be parsed” to “interval
> check”; and `a..b..c` changes from “meaningless nesting” to “step component”. Level 6 falls
> between `+` (level 5) and `<<` (level 7), following mathematical convention: an interval is a
> tightly binding construct, and its upper bound is naturally a complete arithmetic expression.
>
> **Integer shifts**: `Int` is a signed 64-bit integer, and `>>` is an **arithmetic right shift**
> (replicating the sign bit): `-8 >> 1 == -4` and `-1 >> 1 == -1`; `<<` is a left shift that fills
> the low bits with zeros. The shift amount is interpreted as a 32-bit unsigned integer and must be
> less than 64; otherwise, runtime error E6007 is reported with the source location. Negative shift
> amounts and the usual shift amounts `>= 64` both fail; bits are not silently taken modulo 64.
> Overflow of the value itself (bits shifted out) is not an error.
>
> **Integer division and modulo**: `/` truncates toward zero; `%` computes a remainder whose sign
> follows the divisor (RFC-011b): `-7 / 2 == -3`, `-7 % 2 == 1`, and `-7 % -2 == -1`. The two
> operators do not satisfy the identity `a == (a / b) * b + a % b`: when `a = -7` and `b = 2`, the
> right-hand side is `-5`.

### 2.3 Function Calls

```
FnCall      ::= Expr '(' ArgList? ')'
ArgList     ::= Expr (',' Expr)* (',' NamedArg)* | NamedArg (',' NamedArg)*
NamedArg    ::= Identifier '=' Expr
```

Named arguments use `name = value` (RFC-010 §Function Definitions, RFC-011 §Construction Forms).
Positional arguments must precede named arguments; named arguments may list their formal parameters
in any order:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

add(3, 5)          // Positional
add(a = 3, b = 5)  // Named
add(b = 5, a = 3)  // Any order
add(3, b = 5)      // Mixed, with positional arguments first
```

An incorrect argument name reports **E1014**. A positional argument and a named argument occupying
the same formal parameter slot, or a positional argument appearing after a named argument, reports
**E1111**. Naming the same formal parameter more than once reports **E1015**. A mismatched argument
count reports **E1010** (see the RFC-013 error code table).

**Unnamed parameters and named arguments**: signature parameter positions permit a bare type form
(`mk: (Int, Int) -> Int`). This is an **unnamed typed parameter**—the type constraint applies by
position, while the name belongs to the implementation (the lambda header; see the shorthand rules
in [RFC-007](../../rfc/accepted/007-function-syntax-unification.md)) and does not enter the
contract. An unnamed parameter cannot be referenced by a named argument (there is no name to
reference) and can only be passed positionally. To include names in the contract, use
`mk: (a: Int, b: Int) -> Int`. A bare identifier must be a declared type; an error is reported if
the type cannot be resolved (see [type-system §3.5](type-system.md#35-函数类型)).

**Named parameters in reverse: names enter the contract, and the declaration is authoritative**. The
parameter names in an implementation header (the parameter list after `=>`) are merely local names
within the body and are bound **by position**—in `f: (a: Int) -> Int = (b) => b`, the implementation
header uses `b`, while callers still write `f(a = 7)`. Type annotations in the implementation header
serve only for comparison; a mismatch with the declaration reports **E1011**. If the implementation
header has more parameters than the runtime parameter positions in the declaration, it reports
**E1112** (`f: () -> Int = (a: Int) => a`)—in both cases, the declaration is the authoritative
source. The reverse case (the implementation omits parameters) does not report an error: the type
layer checks against the declaration’s arity, but positions omitted from the implementation header
have no runtime slots, and arguments landing on them are discarded on the IR side (see the gap
recorded in [type-system §3.5](type-system.md#35-函数类型)).

### 2.4 Member Access

```
MemberAccess::= Expr '.' Identifier
```

### 2.5 Index Access

```
IndexAccess ::= Expr '[' Expr ']'
```

> **Three-layer semantics (RFC-011b)**: `a[i]` is dispatched according to the type of `a`: ①
> built-in containers (List/Vec/Array/Dict/Tuple) use native indexing instructions (the fast path);
> ② user types that implement the `Index` interface dispatch to their `index` method (an
> `Index(Grid, Int, Float)` instantiation in the type body plus a `Grid.index` method); ③ RFC-004’s
> `f[0]` positional binding exists only in binding declarations and does not follow this grammar.
> The key for multidimensional indexing `a[0, 1]` is packed as a tuple. Other types that do not
> implement `Index` are rejected at the type layer.

### 2.6 Type Casts

```
TypeCast    ::= Expr 'as' TypeExpr
```

> **Implementation status (existing gap, not introduced in this version)**: the text above defines
> only the grammar and precedence (§2.4, level 2); the semantics have not been implemented.
> Independently verifiable facts are: ① Parsing: the infix arm for `KwAs` in
> `parser/pratt/led.rs:81` produces `ast::Expr::Cast`; ② Type checking:
> `typecheck/inference/expressions.rs:3847-3853` performs only a **silent re-annotation** on
> `Expr::Cast`—`let _ = self.infer_expr(expr)?;` discards the inner result and then directly returns
> the `target_type` `MonoType`; ③ There is **no** convertibility validation anywhere in the
> repository, and no corresponding diagnostic code (`util/diagnostic/codes/` has no cast entry); ④
> `ir_gen` emits no instructions (`middle/core/ir_gen.rs` only obtains the span and free variables
> of `Expr::Cast` at `:5111` / `:5918` / `:9381`—the first two are span arms of `get_expr_span` /
> `expr_span`, and the third is `collect_free_vars_expr`; none emits instructions); ⑤ Consequently,
> `x as Int` currently neither reports an error nor performs any runtime conversion.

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
RangePattern ::= ('-')? Literal '..' ('-')? Literal   // Endpoints may have a negative sign prefix; negative values are normalized—see the "Range Patterns" note below
```

> **Branch arrows and separators**: branches use `->`; `=>` is used only for lambdas. Branches are
> separated by a newline or `,`—the same rule as “newline or `;`” for statements
> ([RFC-038](../../rfc/accepted/038-statement-termination.md)).

> **Variant-set requirements for variant destructuring** (RFC-010b): `EnumPattern` supports bare
> variant names (`ok(v)`, `some(x)`) and qualified path forms (`Result.ok(v)`,
> `result.Result.err(_)`, `Option.none()`, `Option.none`), adjudicated by the scrutinee, and
> requires the scrutinee type to be a **sum type whose variant set is present**. The type name and
> module prefix in a qualified form must match the scrutinee; otherwise, E1002 is reported. Omitting
> parentheses for a variant with a payload (such as `Option.some`) reports an argument-count
> mismatch, E1010. A variant set enters the checker only through a type definition or a `use`
> import—`Result`/`Option` are defined by `std.result`/`std.option`, and `use std.result` /
> `use std.option` must appear before use (whole-module and grouped `use std.{...}` forms are
> equally valid); otherwise, variant destructuring reports E1002. Exhaustiveness is determined in
> the same way: a fallback arm is exempt from exhaustiveness; without a fallback arm, the entire
> variant set is checked. The criteria for a fallback pattern and complete variant coverage are
> defined in RFC-010b §Exhaustiveness and Reachability—`some(5)` covers only the value 5 and does
> not count as coverage of the `some` variant.

> **Pattern bindings, or-patterns, and guards** (RFC-010b):
>
> - **Bindings**: a bare identifier in a pattern introduces a **new name**—it is neither a
>   comparison nor an assignment. The name is visible **within the arm**, shadows an outer variable
>   of the same name, and goes out of scope after the arm. The discriminant (such as `ok` in
>   `ok(v)`) is adjudicated by looking it up in the scrutinee’s variant set; a bare name that is not
>   found is a binding.
> - **Or-patterns**: `p1 | p2` tries alternatives in order; if a non-final alternative fails, the
>   next is tried, and if the final alternative fails, control falls through to the next arm. All
>   alternatives must bind **the same set of names**, otherwise E1033 is reported; a binding with
>   the same name exists only once at arm level, and the arm body necessarily reads the value
>   written by the matching alternative.
> - **Guards**: after a pattern matches, the `if` condition is evaluated, and the pattern bindings
>   are visible to the condition; the condition must produce a `Bool`, and if it is false, control
>   falls through to the next arm. An arm **with a guard does not count toward exhaustive coverage**
>   (the guard may not match), but a duplicate variant arm with a guard may be reachable (it refines
>   the preceding arm).
> - **Diagnostics**: missing branch E1030, unreachable branch E1031, duplicate binding within the
>   same pattern E1032, inconsistent or-pattern bindings E1033, and missing fields in a struct
>   pattern E1034; see the [error code reference](../error-code/E1xxx.md) for the code table and
>   messages.
>
> **Range patterns** (issue #405): `lo..hi` is a **closed-interval test**—over the Int domain,
> `x matches lo..hi ⟺ lo <= x <= hi`, so both 80 and 89 match `80..89`. Endpoints must be **integer
> literals** (a negative sign prefix is normalized to a negative value, such as `-5..-1`); other
> literal types (Float/Bool/String/Char) are syntactically valid but are rejected by the type
> checker (E1002; the first version does not support Float ranges). An identifier endpoint in a
> pattern position is a binding name with no matching semantics, and is rejected by the parser
> (E0010). When both endpoints are decidable at compile time, a reversed range (`lo > hi`) is empty,
> never matches, and reports unreachable (E1031); a duplicate range arm with identical endpoints
> likewise reports E1031.
>
> Exhaustiveness interaction: range patterns are the same kind of pattern as literal
> patterns—**checked, partially covering, and non-fallback**. Because the Int domain is open, a
> range arm cannot be exhaustive; a match containing a range arm still requires a
> wildcard/identifier arm as a fallback (E1030). Range arms may appear as alternatives in an
> or-pattern and may carry guards (a failed guard falls through to the next arm, consistent with the
> existing guard rules).
>
> **Separation from the semantics of Range expressions in §2.12**: a range pattern `lo..hi` in a
> pattern position does not construct a Range value; it only performs branch matching, and its
> endpoints are closed intervals. The expression form `a..b` (`for` iteration, `in` interval checks,
> and Range as a first-class value) remains half-open. The two uses of `..` are intentionally
> separate: a pattern is a predicate over a discrete domain, whereas an expression is notation for
> constructing an iteration sequence.

### 2.9 Block Expressions

```
Block       ::= '{' Stmt* Expr? '}'
```

> **Statement termination rules**: separation and newline behavior between Stmts (`;` as an explicit
> separator, newline termination, continuation exceptions, and a leading `(`/`[` never merging) are
> defined by [RFC-038](../../rfc/accepted/038-statement-termination.md); **adjacent statements
> without a separator are a syntax error**. The same rule (newline or explicit separator) is used
> for match branches (see §2.8).

#### 2.9.1 The Three Forms of `{`

In expression positions, `{` has exactly three possible interpretations, determined in a single pass
by its **content**:

| Form                   | Notation          | Type                     | Example          |
| ---------------------- | ----------------- | ------------------------ | ---------------- |
| **Empty block**        | `{}`              | `Void`                   | `x: Void = {}`   |
| **Dictionary literal** | `{ "k": v, ... }` | `Dict(K, V)`             | `d = { "a": 1 }` |
| **Block**              | `{ Stmt* Expr? }` | Trailing expression type | `y = { 1 + 1 }`  |

**Decision order**:

1. `{}` (no content) → **empty block**, value `Void`
2. The first element is a `String ':' Expr` key-value pair → **dictionary literal**
3. Otherwise → **block**, with the value supplied by the trailing expression

> **Why `{}` is not an empty dictionary**: the “emptiness” of an empty dictionary cannot be
> self-describing (it could be either `Dict(K, V)` or an empty block), while the dictionary grammar
> [§1.6.4](#_1-6-4-collections) requires at least one key-value pair. When there is no content on
> which to base a decision, the zero form of the block structure is used: this is consistent with
> `unsafe {}` / `spawn {}` and introduces no special case. Use `dict.new()` for an empty dictionary.
>
> **Why functions need an annotation**: `f = { stmt }` is a **value** (with the trailing
> expression’s type), not a function. To define a function, specify an Fn annotation:
> `f: () -> Int = { 5 }`. This follows the same principle as dictionaries: **the content determines
> the type**, regardless of whether an annotation is present. (See
> [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md), Appendix D.)

**Unified semantics**: the value of every `{}` block is supplied by its **trailing expression**, and
`return` is a nonlocal exit of type `Never`.

| Block Type    | Value Exit          | Empty Block `{}` |
| ------------- | ------------------- | ---------------- |
| Ordinary `{}` | Trailing expression | `Void`           |
| `unsafe {}`   | Trailing expression | `Void`           |
| `spawn {}`    | Trailing expression | `Void`           |

**Core principles** (see [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md)):

- **A block’s value = its trailing expression** (the last expression), the sole exit, with no
  exceptions
- If the final item is an **assignment statement**, the block value is `Void`; write `Void`
  explicitly if you want `Void`
- **`return` exits the nearest function boundary** (passing through every block, rather than
  “returning to the block”), and has type `Never`; `Never <: T`

> holds for every type (principle of explosion), so it may appear in any return-type position. The
> module initialization layer (Script top level) has no function boundary, so `return` is rejected
> at compile time there (`E1109`; see §3.11)

- The expression form `= expr` directly supplies the value

```yaoxiang
// Ordinary {} block: the trailing expression supplies the value
result = {
    x = compute()
    x                // The block's value
}

// unsafe {} block: the trailing expression supplies the type definition
SqliteDb = unsafe {
    SqliteDb: Type = {
        handle: *Void
    }
    SqliteDb         // The block's value
}

// spawn {} block: the trailing expression supplies the result
(a, b) = spawn {
    result1 = fetch("url1"),
    result2 = fetch("url2")
    (result1, result2)   // The block's value
}

// return: passes through the block and exits the function
f: (n: Int) -> Int = {
    if n < 0 {
        return 0     // Exits both the if and the function body
    }
    n * 2            // Trailing expression
}
```

#### Is `name = { ... }` a Function or a Block Value?

`name = { ... }` may be either a function definition (RFC-007’s “empty-parameter minimal form”) or a
block-value binding. It is resolved by **annotation first, with function as the default** (RFC-010a,
Appendix D):

| Case                                  | Result          | Example                            |
| ------------------------------------- | --------------- | ---------------------------------- |
| The value is a Lambda (`=>`)          | Function        | `f = () => 5` → `f()` = 5          |
| The annotation is a function type     | Function        | `f: () -> Int = { 5 }` → `f()` = 5 |
| The annotation is a non-function type | **Block value** | `x: Int = { 5 }` → `x` = 5         |
| No annotation                         | Function        | `f = { 5 }` → `f()` = 5            |

**The annotation is the type**: `x: Int = ...` declares that `x` is an `Int`, so `{ ... }` evaluates
to an `Int`; `f: () -> Int = ...` declares that `f` is a function, so `{ ... }` is a function body.

To evaluate `{ ... }` immediately, **write the target type** (no new syntax is needed):

```yaoxiang
// Block value: evaluated immediately
x: Int = {
    y = 5
    y            // x = 5
}

// Function: no annotation means function by default
f = { 5 }        // f() = 5
```

#### Nested Function Types: Curried or Returning a Function?

There are two ways to read a nested function type on the right-hand side of `->`, distinguished by
**parentheses** (RFC-004):

| Notation                        | Meaning              | Invocation               |
| ------------------------------- | -------------------- | ------------------------ |
| `(a: Int) -> (b: Int) -> Int`   | **Curried**          | `f(1)(2)`                |
| `(a: Int) -> ((b: Int) -> Int)` | **Returns function** | `g(1)` yields a function |

The basis is: **the annotation is the type**. `g: (a: Int) -> ((b: Int) -> Int)` declares that
`g(1) : (b: Int) -> Int`, so `g(1)` must **be** that function, rather than “the next set of
parameters”.

```yaoxiang
// Curried: supply the two parameter groups in sequence
add: (a: Int) -> (b: Int) -> Int = { a + b }
add(1)(2)        // → 3

// Returns a function: only the outer parameter is supplied; the result is a function
adder: (n: Int) -> ((x: Int) -> Int) = (x) => x + n
adder(10)(5)     // → 15
h = adder(10)    // The returned function can be stored in a variable or passed around
```

An unparenthesized nested `Fn` is always curried (including RFC-011’s type-parameter form):

```yaoxiang
identity: (T: Type) -> (x: T) -> T = (x) => x   // Curried
identity(5)      // → 5
```

**Type checking**: the parentheses declare the return type, and the body must produce that type.
`f: () -> (() -> Int) = { 7 }` is an error—the expected type is `() -> Int`, but the actual type is
`Int` (E1002).

### 2.10 Lambda Expressions

```
Lambda      ::= '(' ParamList? ')' '=>' Expr
            |  '(' ParamList? ')' '=>' Block
            |  Identifier '=>' Expr

裸单参形态（`Identifier '=>' Expr`）只允许**单个标识符、不带类型注解**；多参或带注解一律用括号式。
```

Parameters in a lambda header must be **named**: the name is the only way to refer to a parameter
within the body. Bare type items belong only to signature positions, while names are supplied by the
lambda header—the two forms of signature parameter and the ownership of names are described in
[type-system §3.5](type-system.md#35-函数类型).

### 2.11 Error Propagation Operator

```
ErrorPropagate ::= Expr '?'
```

The `?` operator is a postfix operator with the same precedence as `.`. For the `Result(T, E)` type:

- On `Ok(v)`, extract the value `v` and continue execution
- On `Err(e)`, propagate the error upward (`return Err(e)`)

```yaoxiang
process: (data: Data) -> Result(Data, Error) = {
    validated = validate(data)?     // Extracts the value on success; propagates upward on failure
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
> time; a dynamic `c` receives a runtime zero check (E6001 family; it will be promoted to Result
> once the error system is implemented). `c < 0` is valid, and the direction of the interval is
> reversed according to its sign (`10..0..(-2)` descends).
>
> **Separation in pattern positions**: a match range pattern `lo..hi` (§2.8) does not construct a
> Range value; its endpoints define a closed-interval test. The expression form `a..b` in this
> section remains half-open.

### 2.13 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

`ref` creates shared ownership. The compiler automatically selects Rc (single-task) or Arc
(cross-task), and users need not be concerned with implementation details.

```yaoxiang
data = ref heavy_data
spawn { use(data) }   // Across tasks: the compiler automatically selects Arc
```

### 2.14 unsafe Expressions

```
UnsafeExpr  ::= 'unsafe' Block
```

`unsafe` blocks are used to define opaque types and manipulate raw pointers. Use `return` to return
a type definition to the enclosing scope.

**Semantics**:

- Types and raw pointer operations may be defined within `unsafe {}`
- The returned type is available outside `unsafe {}`
- Accessing a type’s fields requires unsafe permission

```yaoxiang
// Define an opaque type inside an unsafe block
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

- Every `{}` block creates a scope
- An inner scope may access variables in outer scopes
- An outer scope cannot access variables in an inner scope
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

- `x = value`: searches outward along the scope chain for x; if found, assigns to it; otherwise,
  declares a new binding
- `mut x = value`: explicitly declares a new mutable binding and prohibits the same name in an outer
  scope
- Any name may be declared only once within the same scope

> **Detailed definition**: see the [Module System Specification](modules.md#第四章作用域) for the
> complete rules on scopes, variable declarations, and shadowing.

---

## Chapter 3: Statements

### 3.1 Statement Categories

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

Elements of the right-hand value are bound to patterns positionally; bare identifiers in a pattern
introduce **new names** (using the same rule as match patterns), and are neither comparisons nor
assignments to existing names. The right-hand value’s arity must match the destructuring pattern’s
arity.

```yaoxiang
(a, b) = (1, 2)
```

### 3.3 return Statements

```
ReturnStmt  ::= 'return' Expr?
```

**Semantics**: `return` is a **nonlocal exit** that exits the nearest **function boundary** (passing
through every block—including `if` / `while` / `for` / `match` / bare blocks / `spawn` / `unsafe`)
and passes its value to the caller. It does **not** “return to the block”.

**Type**: `return e : Never` (`e : T`). `Never <: T'` holds for every `T'` (principle of explosion;
see [Type System §2.2](type-system.md)), so `return` may appear in any return-type position without
requiring an additional rule.

**Relationship to block evaluation**: a block’s value is always its **trailing expression** (see
§2.9). As a block, `{ return n }` has the value `n` and type `Never`; at the same time, `return`
exits the function. **Both facts hold simultaneously**, coexisting through the principle of
explosion.

`return` and the trailing expression together make “early return” possible, without requiring
`return` to have a special rule for functions—see
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1          // Exits the if and the function (type Never)
    }
    n * factorial(n - 1)  // Trailing expression = the block's value
}
```

### 3.4 break Statements

```
BreakStmt   ::= 'break'
```

**Semantics**: immediately terminates the innermost enclosing `while`/`for` loop, transferring
control to after the loop body.

- **Exits only the nearest level**: `break` always applies to the innermost loop containing it. To
  exit multiple levels in nested loops, extract the inner loop into a function and use `return` to
  return from it, or use a flag (break/continue have no labels; if loop labels are introduced in the
  future, they will follow the loop declaration syntax through the RFC process and be adjudicated
  together with the proof pipeline’s multi-exit design)
- **Permitted only inside a loop body**: `break` may appear only in a `while`/`for` loop body
  (including nested blocks/if/match statements within the body). Use outside a loop is a compilation
  error (E1102 `'break' outside of a loop`)
- **Does not affect termination proofs**: `break` does not participate in termination arguments—it
  provides neither a measure nor a decreasing step in a measure; the loop’s termination obligation
  is independent of `break` and is triggered by the refinement type system (see
  [type-system §8.5](type-system.md#85-terminates终止测度谓词)).
- **Borrow semantics**: the control-flow edge of a break participates in the structural cut of
  RFC-009a’s reverse-BFS liveness analysis (iterations exited by the break do not participate in
  back-edge liveness derivation)

```yaoxiang
mut i = 0
while i < 10 {
    i = i + 1
    if i == 3 {
        break              // Control proceeds after the loop; i == 3
    }
}

// Nested loops: break exits only the inner loop
while j < 3 {
    while k < 10 {
        if k == 2 { break }    // Terminates only the inner loop
    }
    j = j + 1                  // Reached after every outer iteration
}
```

### 3.5 continue Statements

```
ContinueStmt::= 'continue'
```

**Semantics**: skips the remaining statements in the current iteration and proceeds directly to the
next iteration of the innermost enclosing loop—`while` reevaluates its condition, and `for` takes
the next element.

- **Applies only to the nearest level**: like `break`, it has no label
- **Permitted only inside a loop body**: use outside a loop is a compilation error (E1102)

```yaoxiang
mut sum = 0
mut n = 0
while n < 5 {
    n = n + 1
    if n == 3 {
        continue           // Skips the accumulation below; n == 3 is not included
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

YaoXiang’s for-loop semantics differ from those of traditional languages: **each iteration binds a
new value rather than modifying the same variable**.

```yaoxiang
// Example: for i in 1..5
for i in 1..5 {
    print(i)
}
```

**Execution process**:

| Iteration | Behavior of the Loop Variable                                                                            |
| --------- | -------------------------------------------------------------------------------------------------------- |
| 1st       | Creates a new binding `i = 1`, executes the body, and prints 1                                           |
| 2nd       | Creates a new binding `i = 2` (the previous binding has been destroyed), executes the body, and prints 2 |
| 3rd       | Creates a new binding `i = 3`, executes the body, and prints 3                                           |
| 4th       | Creates a new binding `i = 4`, executes the body, and prints 4                                           |
| End       | The loop body ends and the binding is destroyed                                                          |

**Key point**: after each iteration ends, the binding created in that iteration is destroyed. The
next iteration is an entirely new binding and has no relationship to the previous iteration’s
binding.

#### 3.9.2 Difference Between for and for mut

| Syntax              | Loop Variable Mutability | Description                                     |
| ------------------- | ------------------------ | ----------------------------------------------- |
| `for i in 1..5`     | Immutable                | The binding cannot be modified in the loop body |
| `for mut i in 1..5` | Mutable                  | The binding can be modified in the loop body    |

```yaoxiang
// Valid: each iteration binds a new value, so no modification is needed
for i in 1..5 {
    print(i)  // Reads the value of i
}

// Error: an immutable binding cannot be modified
for i in 1..5 {
    i = i + 1  // Error: an immutable binding cannot be modified
}

// Valid: for mut permits modifying the binding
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

This rule applies to all code blocks. See [4.3 Shadowing Rules](modules.md#43-遮蔽规则).

#### 3.9.4 Comparison with Other Languages

| Language | for-Loop Variable Semantics                                  |
| -------- | ------------------------------------------------------------ |
| YaoXiang | Binds a new value on every iteration                         |
| Rust     | Modifies the same variable (requires `mut`)                  |
| Python   | Modifies the same variable (does not require `mut`)          |
| C/C++    | Modifies the same variable (requires a pointer or reference) |

**Design rationale**: YaoXiang adopts binding semantics because:

1. **It better matches natural semantics.** In natural language, “for each element x in a set” means
   that every x is an independent entity. YaoXiang’s `for i in 1..5` reads as “for each i from 1
   through 5”; the i in each iteration is an entirely new binding, consistent with human intuition.

2. **It avoids accidental modification.** Default immutable binding semantics mean that the loop
   variable cannot be accidentally modified in the loop body. There is no need to worry about
   accidentally writing `i = ...` somewhere in a complex loop body and creating a bug that is
   difficult to track.

3. **A high-performance solution is readily available.** When reuse between iterations is genuinely
   needed (such as for an accumulator or cache), the `for mut` declaration switches to mutable
   binding mode. This is clearer than implicit shared state—the intent is expressed explicitly
   through syntax rather than hidden in runtime behavior.

### 3.10 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' Expr (',' Expr)* '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' 'mut'? Identifier 'in' Expr '{' Expr '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
```

**spawn block**: explicitly declares a concurrency domain; expressions within the block execute
concurrently.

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

**spawn blocks capture outer variables** (RFC-024 §2.3, value-capture semantics):

- When the block body references an outer variable = **Move value capture**: the value is
  snapshotted into the closure environment at the spawn creation point, and the block body reads it
  through the environment (LoadUpvalue)
- **Primitives** (Int/Float/Bool/Char) are copied, and the outer variable is unaffected
- For **handle types** (Struct/String/List, etc.), the snapshot copies the handle and shares the
  underlying object; in the Embedded runtime (the default), it is the same thread and heap, so the
  handle remains valid
- Sharing among multiple tasks requires an explicit `ref` (§2.13; the compiler automatically selects
  Rc/Arc)
- An outer variable referenced by a `return` within the block is captured in the same way

```yaoxiang
t1 = 1 + 1
t2 = 2 + 2
result = spawn {
    return t1 + t2    // t1/t2 are value-captured; result == 6
}
```

---

### 3.11 Program Entry Point and Top-Level Statements

A source file has two roles from the compiler’s perspective, **determined by whether `yaoxiang.toml`
exists**:

| Role       | Determination                                       | Program Body                                                                        |
| ---------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Script** | A single file run directly, without `yaoxiang.toml` | **Top-level statements** (executed in written order); `main` is an ordinary binding |
| **Bin**    | `yaoxiang.toml` exists                              | **The `main` function**; top-level executable statements are prohibited             |

#### Script: Top-Level Statements Are the Program

Without a manifest, a file is a “script”, and **top-level statements execute in written order**
(top-level **binding initialization** as a whole comes first; see
“[Initialization of Top-Level Bindings](#initialization-of-top-level-bindings)” below):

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

main()                       // ← This line must be included
```

> **Why is `main` not called automatically?** The top-level statements are already the program body.
> If `main` were also called implicitly, a script containing an explicit `main()` would execute
> twice. The two rules cannot coexist, so a Script has only one execution entry point: its top-level
> statements.

The top level likewise **must not use `return`**: the Script top level is the module initialization
layer and has no function boundary to exit from (RFC-010a rule ②). The compiler reports `E1109`
rather than silently terminating initialization at runtime and skipping the remaining top-level
statements. To end a top-level sequence early, place it in a function and control the exit at the
call site.

#### Bin: `main` Is the Entry Point

When a manifest is present, the file is an “executable target”, and:

- It must define a **binding** named `main`, whose value may be either a value or a function (#388
  decision: entry points are determined by the existence of the binding—a function is already a
  value, and the two differ only in evaluation strategy): a `main` function is called with zero
  arguments at entry; a `main` value executes when evaluated during initialization
- Top-level executable statements are prohibited—the program body is `main`

```yaoxiang
main: () -> Void = {
    print("hello")
}
```

A `main` value is equally valid—it executes when evaluated during initialization, within the
initialization sequence (following the global binding topological order, with independent bindings
in source order):

```yaoxiang
main = {
    print("hello")
}
```

A missing `main` is a compilation error (without `main`, all functions are unreachable). A
non-callable `main` value (such as `main: Int = 5`) is valid but has no observable effect—this is
analogous to Rust’s empty `fn main() {}`.

> **Library files**: files used by other files through `use`, or files referenced by `[lib].path` /
> `[exports]`, do not require `main`—they are not program entry points.

#### Initialization of Top-Level Bindings

The initialization values of top-level bindings are **evaluated at runtime** and are not required to
be compile-time constants:

```yaoxiang
answer: Int = { 42 }              // Block value
inc: (Int) -> Int = (x) => x + 1
computed: Int = inc(41)           // Function call
```

Initialization executes in **dependency order**, independent of written order (dependencies are
initialized first; bindings without dependencies are initialized in declaration order):

```yaoxiang
derived: Int = base * 3           // References base, which is declared later
base: Int = 7                     // Initialized first (topological sorting)
```

Furthermore, **all binding initialization precedes the execution of top-level statements**—side
effects in binding initializers occur before any top-level statement, regardless of how the two are
interleaved in the source:

```yaoxiang
print("a")                        // Executes later
x = { print("b") }                // Executes first (binding initialization as a whole comes first)
print("c")                        // Output order: b, a, c
```

A circular dependency is a compilation error (the names on the cycle are listed):

```yaoxiang
a: Int = b + 1
b: Int = a + 1                    // Error: a → b → a
```

> **Design basis**: RFC-029f (file role model), RFC-010a, Appendix D (block binding decisions).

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
entirely under RFC-029g and is now an ordinary identifier. See §1.4.1 for the literal reserved words
`true` / `false` / `void`, and §1.4.3 for the metatype name `Type` and the built-in type names
`Void` / `Never` / `Int` / `Float` / `Bool` / `Char` / `String`.

### A.1 Control Flow

```
if Expr Block (else if Expr Block)* (else Block)?
match Expr { MatchArm+ }
while Expr Block
for 'mut'? Identifier 'in' Expr Block
break | continue          // Only inside a loop body (§3.4 / §3.5)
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

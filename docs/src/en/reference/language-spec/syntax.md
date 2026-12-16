# Syntax Specification

This document defines the syntax specification of the YaoXiang programming language, including
lexical structure, grammar rules, and operator precedence.

---

## Chapter 1: Lexical Structure

### 1.1 Source Files

YaoXiang source files must use UTF-8 encoding. Source files usually use the `.yx` extension.

### 1.2 Lexical Token Categories

| Category   | Description                               | Examples                  |
| ---------- | ----------------------------------------- | ------------------------- |
| Identifier | Starts with a letter or underscore        | `x`, `_private`, `my_var` |
| Keyword    | Reserved words predefined by the language | `use`, `mut`, `and`       |
| Literal    | Fixed values                              | `42`, `"hello"`, `true`   |
| Operator   | Operator symbols                          | `+`, `-`, `*`, `/`        |
| Separator  | Syntactic separators                      | `(`, `)`, `{`, `}`, `,`   |

### 1.3 Keywords

YaoXiang has **17 keywords** (`keyword_from_str` in `src/frontend/core/lexer/state.rs`, each
corresponding to one `TokenKind`):

```
use     spawn   ref     mut
if      else    match   while   for
in      return  break   continue
as      unsafe  and     or
```

`and` / `or` are **keywords** for logical AND / OR (Zig-style; `and` binds more tightly than `or`,
see levels 10–11 in §2.2); unary negation is the `!` symbol and is orthogonal to them.

These keywords have special meanings in every context and cannot be used as identifiers.

> **`type` is no longer a keyword** (RFC-010): use the `Name: Type = { ... }` notation to define a
> type. Both `keyword_from_str` and the `TokenKind` enum header
> (`src/frontend/core/lexer/tokens.rs`) are annotated with “RFC-010: 'type' keyword removed”.
>
> **`pub` is no longer a keyword** (RFC-029g, accepted on 2026-10-02): the language has no
> visibility mechanism. `pub` has been removed entirely from lexing, the AST, type checking,
> dead-code exemptions, the formatter, and the LSP
> ([RFC-029g](../../rfc/accepted/029g-remove-pub-and-auto-bind.md)). It is now merely an ordinary
> identifier—the old form `pub x = 1` reports undefined name E1001. All top-level bindings are
> importable by default, and modifiers make no difference to visibility
> ([RFC-029](../../rfc/accepted/029-module-semantics.md)).

### 1.4 Reserved Words

YaoXiang's "reserved words" are divided into three layers, recognized by the parser and type checker
at different stages:

#### 1.4.1 Literal Reserved Words

Literal identifiers that have dedicated tokens in the parser and cannot be used as ordinary
identifiers:

| Identifier | Owning Type | Description                                                                                                   |
| ---------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `true`     | Bool        | Boolean true value                                                                                            |
| `false`    | Bool        | Boolean false value                                                                                           |
| `void`     | Void        | Void literal (Unit value). Lowercase `void` is a value literal; uppercase `Void` is a type name (see §1.4.3). |

> **`Type` is not in this layer**: it has **no** dedicated `TokenKind` (it is absent from the
> `TokenKind` enum in `src/frontend/core/lexer/tokens.rs`, and `keyword_from_str` has no
> corresponding branch). The parser treats it as an ordinary identifier, while the type checker
> recognizes it as a meta type in type positions. Thus, in expression positions, `Type` may be
> shadowed by a local binding. It is a **meta type name**, not a keyword.

#### 1.4.2 Variant Names

Variant names are recognized by the parser in **pattern** contexts (bare names are adjudicated
according to the variant set of the scrutinee type; see §2.8). In **expression** contexts,
constructing a variant requires type qualification—`Result(Int, String).ok(5)`, `Option(T).some(v)`,
`Color.green()` (under RFC-010's record syntax and types: variant constructors are function-typed
fields in a type definition, and a bare name such as `ok(5)` is not a constructor call).

| Variant Name | Owning Type | Description                      |
| ------------ | ----------- | -------------------------------- |
| `some(T)`    | Option      | Option value variant constructor |
| `ok(T)`      | Result      | Result success variant           |
| `err(E)`     | Result      | Result error variant             |

#### 1.4.3 Built-in Type Names

The following type names are pre-registered by the type checker and can be used in type positions
without importing them. The parser treats them as ordinary identifiers—**they are not reserved words
and can be shadowed by local bindings (not recommended)**.

| Type Name | Logical Correspondence | Description                                                                                                                                        |
| --------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`    | ⊤ (true/Unit)          | A zero-field product type with exactly one inhabitant (the `void` literal; see §1.4.1)                                                             |
| `Never`   | ⊥ (false/empty type)   | A type with zero variants and zero inhabitants. No expression can produce a `Never` value. `Never <: T` holds for every `T` (explosion principle). |
| `Int`     | —                      | Signed integer                                                                                                                                     |
| `Float`   | —                      | Floating-point number                                                                                                                              |
| `Bool`    | —                      | Boolean value: `true` / `false`                                                                                                                    |
| `Char`    | —                      | Unicode character                                                                                                                                  |
| `String`  | —                      | String                                                                                                                                             |

### 1.5 Identifiers

Identifiers start with a letter or underscore; subsequent characters may be letters, digits, or
underscores. Identifiers are case-sensitive.

Special identifiers:

- `_` is used as a placeholder, indicating that a value should be ignored
- Identifiers beginning with an underscore denote private members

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

> **A dictionary literal requires at least one key-value pair**: `{}` is **not** an empty
> dictionary—it is an empty block (the value `Void`; see [§2.9](#_2-9-block-expressions)). Use the
> constructor `dict.new()` for an empty dictionary:
>
> ```yaoxiang
> empty = dict.new()                  // ✅ Empty dictionary
> d = { "a": 1 }                       // ✅ Dictionary literal
> wrong = {}                           // ❌ Not a dictionary, but an empty block (Void)
> ```
>
> **The criterion is content**: The `Dict` grammar requires at least one `String ':' Expr`. Since
> `{}` has no content on which to base a decision, it takes the zero form of the block structure. A
> non-empty form is self-describing through its content (`{ "k": v }` has a key-value pair →
> dictionary)—the same principle as `f = { 5 }` producing an `Int` value rather than a function:
> **the type is determined by the content**.

> Set has no literal grammar and no runtime representation—when a set type is planned, it will be
> completed following the Dict pattern (`std.set` + `HeapValue::Set`). The destination of List/Dict
> literals is determined by the contextual type annotation: bare literals and `List(T)` annotations
> both resolve to growable lists—the growable-list type surface has the single name `Vec(T)`, and
> after source-name normalization, `List(T)` annotations and `Vec(T)` resolve to the same type
> surface; `Array(T, N)` annotations applied directly to a literal resolve to a fixed-length array.
> Implicit List→Array conversion is prohibited.
>
> Array literal semantics:
>
> - The number of elements must equal N; otherwise, compile-time E1002 is reported. An empty literal
>   with a nonzero N is rejected as well
> - Every element type must be compatible with T; otherwise, compile-time E1002 is reported
> - N's grammatical forms are: an integer literal (possibly negative), a constant name, or a
>   constant expression beginning with a compile-time value-parameter reference and continued with
>   infix arithmetic (such as `2+3` or `N+1`). It participates in the count check as its folded
>   value (`2+3` has the same form as `5`)
> - Parse-time rejection: floating-point/string seeds (E0010) and incomplete expressions (such as
>   `2+`, E0012); an identifier followed by `(` takes the constructor type path—a function call
>   cannot be used as a type-position argument (E1003)
> - When N is a symbolic constant (such as a function `const` parameter in `Array(Int, n)`), count
>   validation is deferred to the refinement type phase
> - In v1, nested array literals (`Array(Array(Int,2),2) = [[1,2],[3,4]]`) are rejected at compile
>   time and require explicit construction at each level; recursive resolution is deferred to a
>   later version

#### 1.6.5 List Comprehensions

```
ListComp    ::= '[' Expr ( 'for' Identifier 'in' Expr ( 'if' Expr )? )+ ']'
```

> **#401 (implementation completion)**: `if` filters and multiple generator clauses are implemented
> as of this version. The previous grammar was written as `(',' Expr)* ('if' Expr)?`, which had no
> implementation counterpart (neither comma-appended expressions nor multiple generators were
> supported), and the parser omitted the `if` filter entirely (after parsing the iterable, it
> expected `']'` directly and reported `E0010 Expected RBracket, found KwIf`). The semantics are now
> established according to industry-standard practice: there may be one or more generator clauses,
> expanded as nested loops; each clause may carry at most one `if` filter, whose condition must be
> `Bool` (a non-Bool value reports `E1054`); the iterable or condition of a later clause may refer
> to iteration variables bound by earlier clauses.

> **Tightened behavior (migration record)**: The iteration-variable grammar has always been
> `'for' Identifier 'in'`, but the old implementation parsed the pattern through the full Pratt
> parser—after `'in'` was registered as an infix operator, `x` would swallow `in items` as a
> membership expression. After the fix, non-identifier patterns fail to parse directly and no longer
> fall back to `_` as in the old implementation (silently swallowing the error). Affected forms:
> previously parseable forms such as `[x for (a, b) in pairs]` now produce an error. This form never
> had defined behavior (the variable was always `_`), so tightening it is correct and incurs no
> semantic migration cost.

#### 1.6.6 Membership Testing

```
Membership  ::= Expr 'in' Expr
```

> `in` is a binary relational operator that returns `Bool`—`true` when found and `false` when not
> found, without reporting an error. The semantics are split: `[]` asserts existence and retrieves a
> value (reporting an error on failure), whereas `in` asks whether it exists (not finding it is a
> normal `false`). Supported right operands are: List / Array / Dict (key set) / Tuple / String
> (substring) / Range (interval). `in` is a first-class Horn predicate and serves as the basis for
> compile-time provable propositions during the refinement type phase. (Set is omitted from the list
> of right operands—Set has no runtime representation; see §1.6.4.)

### 1.7 Comments

```
// 单行注释

/* 多行注释
   可以跨越多行 */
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

> **Unary prefix operators** (`!` `-` `+`) bind tightly: they rank below only call and member
> access, and above all binary operators. Therefore, `!a == b` ≡ `(!a) == b` (Zig-style semantics);
> `!` is a purely unary operation, does not participate in short-circuiting control flow, and is
> orthogonal to the `and`/`or` keywords (which short-circuit) (RFC-010 is the authoritative
> definition).

> **Range binding power**: `..` has binding power (6, 7)—the left value 6 is lower than addition
> (7), while the right value 7 consumes addition but not same-level `..`. Comparison before and
> after the change:
>
> | Expression   | Before the Change (level 1, right-associative)                                                                   | After the Change ((6,7), left-associative)                                           |
> | ------------ | ---------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
> | `x in 1..10` | `x in 1..10` (`in`'s right operand is level 4, and level-1 `..` cannot consume it, so it is actually unparsable) | `x in (1..10)`—the entire interval is the right operand of `in`                      |
> | `0..n+2`     | `(0..n)+2` (right-associativity trap: the upper bound is consumed, and the `for` loop reports E3004 directly)    | `0..(n+2)`—the upper bound is an arithmetic expression                               |
> | `a == b..c`  | `a == (b..c)` (level-1 `..` < level-3 `==`, so it is naturally grouped as a whole)                               | `a == (b..c)`—**semantics unchanged**; `..` still binds more tightly than comparison |
> | `1..2*3`     | `(1..2)*3`                                                                                                       | `1..(2*3)`—the upper bound is an arithmetic expression                               |
> | `a..b..c`    | `a..(b..c)` (right-associative chain with meaningless nested Ranges)                                             | `(a..b)..c`—**step form** (`c` is the step size)                                     |
>
> The net effect is that a compound upper bound such as `for i in 0..n+2` changes from “parses
> successfully but reports E3004” to “directly usable”; `x in 1..10` changes from “unparsable” to
> “interval checking”; and `a..b..c` changes from “meaningless nesting” to a “step component.” Level
> 6 falls between `+` (level 5) and `<<` (level 7), following mathematical convention: an interval
> is a tightly binding construct, so its upper bound is naturally a complete arithmetic expression.
>
> **Integer shifts**: `Int` is a signed 64-bit integer, and `>>` is an **arithmetic right shift**
> (the high bits are filled with the sign bit): `-8 >> 1 == -4` and `-1 >> 1 == -1`; `<<` is a left
> shift that fills the low bits with zero. The shift count is interpreted as an unsigned 32-bit
> number, and this value must be less than 64; otherwise, a runtime E6007 error is reported with the
> source location. Both negative shift counts and ordinary shift counts `>= 64` fail; no silent
> modulo-64 behavior is applied. Overflow of the value itself (bits shifted out) is not an error.

### 2.3 Function Calls

```
FnCall      ::= Expr '(' ArgList? ')'
ArgList     ::= Expr (',' Expr)* (',' NamedArg)* | NamedArg (',' NamedArg)*
NamedArg    ::= Identifier '=' Expr
```

Named arguments use `name = value` (RFC-010 §Function Definitions, RFC-011 §Constructed Forms).
Positional arguments must precede named arguments; named arguments may be specified in any order:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

add(3, 5)          // Positional
add(a = 3, b = 5)  // Named
add(b = 5, a = 3)  // Arbitrary order
add(3, b = 5)      // Mixed, with positional arguments first
```

An incorrect name for a named argument reports **E1014**. A positional argument and a named argument
occupying the same formal parameter slot, or a positional argument appearing after a named argument,
reports **E1111**. Naming the same formal parameter more than once reports **E1015**. An incorrect
number of arguments reports **E1010** (see the RFC-013 error-code table).

**Unnamed parameters and named arguments**: Signature parameter positions allow the bare type form
(`mk: (Int, Int) -> Int`). This is an **unnamed typed parameter**—type constraints apply
positionally, while the name belongs to the implementation (provided by the lambda header; see the
[RFC-007](../../rfc/accepted/007-function-syntax-unification.md) shorthand rules) and is not part of
the contract. An unnamed parameter cannot be referenced by a named argument (because it has no name
to reference) and can only be passed positionally; the form that puts names into the contract is
`mk: (a: Int, b: Int) -> Int`. A bare identifier must be a declared type; if the type cannot be
resolved, an error is reported (see [type-system §3.5](type-system.md#35-函数类型)).

**Named parameters in reverse: the name is part of the contract, and the declaration is
authoritative**. The formal parameter names in an implementation header (the parameter list after
`=>`) are merely local names in the body and are bound **by position**—if an implementation header
for `f: (a: Int) -> Int` writes `b`, the call site still writes `f(a = 7)`. Type annotations in the
implementation header are used only for comparison and report **E1011** if they differ from the
declaration; an implementation header with more formal parameters than the declared runtime
parameter slots reports **E1112** (`f: () -> Int = (a: Int) => a`)—in both cases, the declaration is
the authoritative source. The reverse case (an implementation that omits parameters) does not report
an error: the type layer checks the declared arity, but positions omitted from the implementation
header have no runtime slots, and arguments landing on them are discarded on the IR side (see the
gap recorded in [type-system §3.5](type-system.md#35-函数类型)).

### 2.4 Member Access

```
MemberAccess::= Expr '.' Identifier
```

### 2.5 Index Access

```
IndexAccess ::= Expr '[' Expr ']'
```

> **Three-layer semantics (RFC-011b)**: `a[i]` is dispatched according to the type of `a`—① built-in
> containers (List/Vec/Array/Dict/Tuple) use native indexing instructions (the fast path); ② user
> types that implement the `Index` interface are dispatched to their `index` method (instantiating
> `Index(Grid, Int, Float)` in the type body and adding a `Grid.index` method); ③ RFC-004's `f[0]`
> positional binding exists only in binding declarations and does not use this grammar. The key of a
> multidimensional index such as `a[0, 1]` is packed as a tuple. Other types that do not implement
> `Index` are rejected at the type layer.

### 2.6 Type Casts

```
TypeCast    ::= Expr 'as' TypeExpr
```

> **Implementation status (an existing gap, not introduced in this version)**: The preceding text
> defines only the grammar and precedence (level 2 in §2.4); the semantics have not yet been
> implemented. The independently verifiable facts are: ① Parsing: the `KwAs` infix arm in
> `parser/pratt/led.rs:81` produces `ast::Expr::Cast`; ② Type checking:
> `typecheck/inference/expressions.rs:3847-3853` performs only a **silent reannotation** on
> `Expr::Cast`—`let _ = self.infer_expr(expr)?;` discards the inner result and then directly returns
> the `target_type` `MonoType`; ③ There is **no** convertibility validation anywhere in the
> repository, and there is no corresponding diagnostic code (`util/diagnostic/codes/` has no cast
> entry); ④ `ir_gen` generates no instructions (`middle/core/ir_gen.rs` only obtains the span and
> free variables of `Expr::Cast` at `:5111` / `:5918` / `:9381`—the first two are span arms of
> `get_expr_span` / `expr_span`, and the third is `collect_free_vars_expr`; none of the three
> generates instructions); ⑤ Therefore, `x as Int` currently neither reports an error nor produces
> any runtime conversion.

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
RangePattern ::= ('-')? Literal '..' ('-')? Literal   // Endpoints may carry a negative sign prefix; negative values are normalized—see the “Range Patterns” note below
```

> **Branch arrows and separators**: Branches use `->`; `=>` is used only for lambdas. Branches are
> separated by a newline or `,`—the same rule as “newline or `;`” for statements
> ([RFC-038](../../rfc/accepted/038-statement-termination.md)).

> **Variant-set requirement for variant destructuring** (RFC-010b): `EnumPattern` supports bare
> variant names (`ok(v)`, `some(x)`) and qualified-path forms (`Result.ok(v)`,
> `result.Result.err(_)`, `Option.none()`, `Option.none`), adjudicated according to the scrutinee.
> It requires the scrutinee's type to be a **sum type with the variant set present**. The type name
> and module prefix in a qualified form must match the scrutinee; otherwise, E1002 is reported.
> Omitting parentheses for a payload variant (such as `Option.some`) reports an argument-count
> mismatch, E1010. A variant set enters the checker only through a type definition or a `use`
> import—`Result`/`Option` are defined by `std.result`/`std.option`, and `use std.result` /
> `use std.option` are required before use (whole-module and grouped `use std.{...}` forms have
> equal authority); otherwise, variant destructuring reports E1002. Exhaustiveness checking follows
> the same principle: a fallback arm is exempt from exhaustiveness; without a fallback arm, the
> entire variant set is checked. The criteria for fallback patterns and complete variant coverage
> are specified in RFC-010b §Exhaustiveness and Reachability—`some(5)` covers only the value 5 and
> does not count toward coverage of the `some` variant.

> **Pattern bindings, or-patterns, and guards** (RFC-010b):
>
> - **Bindings**: A bare identifier in a pattern introduces a **new name**—it is neither a
>   comparison nor an assignment. The name is visible **within the arm**, shadows an outer variable
>   of the same name, and goes out of scope after the arm. Discriminant positions (such as `ok` in
>   `ok(v)`) are adjudicated according to the scrutinee's variant set; a bare name that is not found
>   is a binding.
> - **Or-patterns**: `p1 | p2` tries alternatives in order; if a non-final alternative fails, the
>   next is tried, and if the final alternative fails, control falls through to the next arm. All
>   alternatives must bind **the same set of names**, otherwise E1033 is reported; a binding with
>   the same name exists only once at arm level, so the value written by the matching alternative is
>   necessarily the value read by the arm body.
> - **Guards**: After a pattern matches, the `if` condition is evaluated, with pattern bindings
>   visible to the condition; the condition must produce `Bool`; if false, control falls through to
>   the next arm. An arm **with a guard does not count toward exhaustive coverage** (the guard may
>   not match), but a duplicate variant arm with a guard may be reachable (it is a refinement of an
>   earlier arm).
> - **Diagnostics**: A missing branch reports E1030, an unreachable arm reports E1031, a duplicate
>   binding within the same pattern reports E1032, inconsistent or-pattern bindings report E1033,
>   and a struct pattern missing fields reports E1034; see the
>   [error-code reference](../error-code/E1xxx.md) for codes and messages.
>
> **Range patterns** (issue #405): `lo..hi` is an **inclusive-on-both-ends interval test**—over the
> Int domain, `x matches lo..hi ⟺ lo <= x <= hi`; both 80 and 89 match `80..89`. Endpoints must be
> **integer literals** (a negative sign prefix is normalized to a negative value, such as `-5..-1`);
> other literal types (Float/Bool/String/Char) are syntactically valid but rejected by the type
> checker (E1002; Float ranges are unsupported in the first version). An identifier endpoint in a
> pattern position is a binding name with no test semantics and is rejected by the syntax (E0010).
> When both endpoints are decidable at compile time, a reversed range (`lo > hi`) is an empty range
> that never matches and reports unreachable (E1031); a duplicate range arm with the same endpoints
> likewise reports E1031.
>
> Exhaustiveness interaction: range patterns are in the same category as literal patterns—**checked,
> partially covering, and non-fallback**. Because the Int domain is open, a range arm cannot be
> exhaustive; a match containing a range arm still requires a wildcard/identifier arm as a fallback
> (E1030); range arms may appear as or-pattern alternatives and may have guards (a failed guard
> falls through to the next arm, consistent with the existing guard rules).
>
> **Semantically separate from §2.12 Range expressions**: `lo..hi` in a pattern position does not
> construct a Range value; it only performs branch selection, and its endpoints have
> inclusive-on-both-ends semantics. `a..b` in an expression position (`for` iteration, `in` interval
> checking, and Range as a first-class value) remains half-open. The two `..` semantics are
> intentionally separate: the pattern position is a test predicate over a discrete value domain,
> whereas the expression position is constructor notation for an iteration sequence.

### 2.9 Block Expressions

```
Block       ::= '{' Stmt* Expr? '}'
```

> **Statement termination rules**: The separation and newline behavior between Stmts (`;` as an
> explicit separator, newline termination, continuation exceptions, and `(`/`[` at the beginning of
> a line never being merged) is defined by
> [RFC-038](../../rfc/accepted/038-statement-termination.md); **missing separators between adjacent
> statements are a syntax error**. The same rule (a newline or an explicit separator) is used for
> match branches (see §2.8).

#### 2.9.1 The Three Forms of `{`

In expression position, `{` has exactly three possible interpretations, determined once by its
**content**:

| Form                   | Notation          | Type                   | Example          |
| ---------------------- | ----------------- | ---------------------- | ---------------- |
| **Empty block**        | `{}`              | `Void`                 | `x: Void = {}`   |
| **Dictionary literal** | `{ "k": v, ... }` | `Dict(K, V)`           | `d = { "a": 1 }` |
| **Block**              | `{ Stmt* Expr? }` | Tail expression's type | `y = { 1 + 1 }`  |

**Decision order**:

1. `{}` (no content) → **empty block**, with the value `Void`
2. The first element is a `String ':' Expr` key-value pair → **dictionary literal**
3. Otherwise → **block**, with its value provided by the tail expression

> **Why `{}` is not an empty dictionary**: The “emptiness” of an empty dictionary cannot be
> self-describing (it could be either `Dict(K, V)` or an empty block), while the dictionary grammar
> [§1.6.4](#_1-6-4-collections) requires at least one key-value pair. When there is no content on
> which to base a decision, the zero form of the block structure is used: this is consistent with
> `unsafe {}` / `spawn {}` and introduces no special case. Use `dict.new()` for an empty dictionary.
>
> **Why functions require annotations**: `f = { stmt }` is a **value** (with the tail expression's
> type), not a function. To define a function, state a Fn annotation: `f: () -> Int = { 5 }`. This
> follows the same principle as dictionaries: **the type is determined by the content**, not by
> whether an annotation is present. (See Appendix D of
> [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).)

**Unified semantics**: The value of every `{}` block is provided by its **tail expression**, and
`return` is a nonlocal exit of type `Never`.

| Block Type    | Value Provided By | Empty Block `{}` |
| ------------- | ----------------- | ---------------- |
| Ordinary `{}` | Tail expression   | `Void`           |
| `unsafe {}`   | Tail expression   | `Void`           |
| `spawn {}`    | Tail expression   | `Void`           |

**Core principles** (see [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md) for
details):

- **A block's value = the tail expression** (the last expression); it is the sole exit, with no
  exceptions
- If the final item is an **assignment statement**, the block's value is `Void`; to obtain `Void`,
  explicitly write `Void`
- **`return` exits the nearest function boundary** (passing out of every block, rather than
  “returning to the block”), and has type `Never`; `Never <: T`

> holds for any type (explosion principle), so it may appear in any return type position. The module
> initialization layer (the Script top level) has no function boundary, and `return` is rejected at
> compile time there (`E1109`; see §3.11)

- The expression form `= expr` directly provides the value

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

// return: passes through the block and exits the function
f: (n: Int) -> Int = {
    if n < 0 {
        return 0     // Passes out of if and the function body, exiting the function
    }
    n * 2            // Tail expression
}
```

#### Is `name = { ... }` a Function or a Block Value?

`name = { ... }` may be either a function definition (RFC-007's “simplest empty-parameter form”) or
a block-value binding. It is adjudicated by **annotation priority, with function as the default**
(RFC-010a Appendix D):

| Case                                  | Result          | Example                            |
| ------------------------------------- | --------------- | ---------------------------------- |
| The value is a Lambda (`=>`)          | Function        | `f = () => 5` → `f()` = 5          |
| The annotation is a function type     | Function        | `f: () -> Int = { 5 }` → `f()` = 5 |
| The annotation is a non-function type | **Block value** | `x: Int = { 5 }` → `x` = 5         |
| No annotation                         | Function        | `f = { 5 }` → `f()` = 5            |

**An annotation is the type**: `x: Int = ...` declares that `x` is an `Int`, so `{ ... }` evaluates
to an `Int`; `f: () -> Int = ...` declares that `f` is a function, so `{ ... }` is a function body.

To evaluate `{ ... }` immediately, **simply specify the target type** (no new syntax is needed):

```yaoxiang
// Block value: evaluated immediately
x: Int = {
    y = 5
    y            // x = 5
}

// Function: function by default without an annotation
f = { 5 }        // f() = 5
```

#### Nested Function Types: Currying or Returning a Function?

There are two ways to read a nested function type on the right-hand side of `->`, distinguished by
**parentheses** (RFC-004):

| Notation                        | Meaning                | Invocation               |
| ------------------------------- | ---------------------- | ------------------------ |
| `(a: Int) -> (b: Int) -> Int`   | **Curried**            | `f(1)(2)`                |
| `(a: Int) -> ((b: Int) -> Int)` | **Returns a function** | `g(1)` yields a function |

The basis is: **an annotation is the type**. `g: (a: Int) -> ((b: Int) -> Int)` declares that
`g(1) : (b: Int) -> Int`, so `g(1)` must **be** that function, rather than “the next set of
arguments.”

```yaoxiang
// Currying: two sets of arguments supplied layer by layer
add: (a: Int) -> (b: Int) -> Int = { a + b }
add(1)(2)        // → 3

// Returning a function: the outer arguments yield the function
adder: (n: Int) -> ((x: Int) -> Int) = (x) => x + n
adder(10)(5)     // → 15
h = adder(10)    // The returned function can be stored in a variable or passed around
```

An unparenthesized nested `Fn` is always curried (including RFC-011's type-parameter form):

```yaoxiang
identity: (T: Type) -> (x: T) -> T = (x) => x   // Curried
identity(5)      // → 5
```

**Type checking**: The parentheses declare the return type, and the body must produce that type.
`f: () -> (() -> Int) = { 7 }` is an error—the expected type is `() -> Int`, while the actual type
is `Int` (E1002).

### 2.10 Lambda Expressions

```
Lambda      ::= '(' ParamList? ')' '=>' Expr
            |  '(' ParamList? ')' '=>' Block
            |  Identifier '=>' Expr

裸单参形态（`Identifier '=>' Expr`）只允许**单个标识符、不带类型注解**；多参或带注解一律用括号式。
```

The formal parameters in a lambda header must be **named**: the name is the only way to refer to a
formal parameter within the body. Bare type terms belong only to signature positions; their names
are provided by the lambda header—the two forms of signature parameters and the ownership of names
are described in [type-system §3.5](type-system.md#35-函数类型).

### 2.11 Error Propagation Operator

```
ErrorPropagate ::= Expr '?'
```

The `?` operator is a postfix operator with the same precedence as `.`. For the `Result(T, E)` type:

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

// Range is a value: binding, passing, and membership testing
r = 1..10
assert.assert(5 in r, "membership")
for i in r { print(i) }

// Step form (third component, default 1)
for i in 0..10..2 { print(i) }  // 0, 2, 4, 6, 8
for i in 10..0..(-2) { print(i) }  // 10, 8, 6, 4, 2
```

> **Step semantics**: In `a..b..c`, `c` is the step size. The literal `c = 0` is rejected at compile
> time; a dynamic `c` receives a runtime zero check (the E6001 family; elevated to Result once the
> error system is implemented). `c < 0` is valid, and the interval direction reverses with its sign
> (`10..0..(-2)` is descending).
>
> **Separate semantics in pattern positions**: A match range pattern `lo..hi` (§2.8) does not
> construct a Range value, and its endpoints have inclusive-on-both-ends interval-test semantics;
> the expression-position `a..b` in this section remains half-open.

### 2.13 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

`ref` creates shared ownership. The compiler automatically selects Rc (single-task) or Arc
(cross-task), so users need not concern themselves with implementation details.

```yaoxiang
data = ref heavy_data
spawn { use(data) }   // Across tasks: the compiler automatically selects Arc
```

### 2.14 unsafe Expressions

```
UnsafeExpr  ::= 'unsafe' Block
```

`unsafe` blocks are used to define opaque types and operate on raw pointers. Use `return` to return
a type definition to the enclosing scope.

**Semantics**:

- Types and raw-pointer operations may be defined inside `unsafe {}`
- The returned type can be used outside `unsafe {}`
- Accessing the type's fields requires unsafe permission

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
- An inner scope can access variables from an outer scope
- An outer scope cannot access variables from an inner scope
- Variable declarations follow the "assignment-first" principle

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

- `x = value`: Search outward through the scope chain for `x`; if found, assign to it; otherwise,
  declare a new variable
- `mut x = value`: Explicitly declare a new mutable binding; sharing a name with an outer binding is
  prohibited
- Any name may be declared only once within the same scope

> **Detailed definition**: See the [module system specification](modules.md#第四章作用域) for the
> complete rules governing scopes, variable declarations, and shadowing.

---

## Chapter 3: Statements

### 3.1 Statement Categories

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

Bind the elements of the right-hand value to the patterns by position; bare identifiers in a pattern
introduce **new names** (following the same rule as match patterns), rather than performing
comparisons or assigning to existing names. The right-hand value's arity must match the arity of the
destructuring pattern.

```yaoxiang
(a, b) = (1, 2)
```

### 3.3 return Statements

```
ReturnStmt  ::= 'return' Expr?
```

**Semantics**: `return` is a **nonlocal exit** that exits the nearest **function boundary** (passing
through every block—including `if` / `while` / `for` / `match` / bare blocks / `spawn` / `unsafe`)
and hands its value to the caller. It does **not** “return to the block.”

**Type**: `return e : Never` (`e : T`). `Never <: T'` holds for any `T'` (explosion principle; see
[type-system §2.2](type-system.md)), so `return` may appear in any return type position without
requiring an additional rule.

**Relationship to block evaluation**: A block's value is always the **tail expression** (see §2.9).
As a block, `{ return n }` has the value `n` and the type `Never`; at the same time, `return` exits
the function. **Both facts hold simultaneously**, coexisting through the explosion principle.

Together, `return` and tail expressions make “early return” possible without requiring any special
rule for `return` to mean “function”—see
[RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).

```yaoxiang
factorial: (n: Int) -> Int = {
    if n <= 1 {
        return 1          // Passes out of if and exits the function (type Never)
    }
    n * factorial(n - 1)  // Tail expression = the block's value
}
```

### 3.4 break Statements

```
BreakStmt   ::= 'break'
```

**Semantics**: Immediately terminates the innermost enclosing `while`/`for` loop, transferring
control to after that loop's body.

- **Exits only one level**: `break` always affects the innermost loop containing it. When breaking
  out of multiple levels is needed within nested loops, extract the inner loop into a function and
  use `return` to return, or use a flag (break/continue have no labels; if loop labels are
  introduced in the future, they will follow the declaration-side syntax through the RFC process and
  be adjudicated together with the proof pipeline's multi-exit design)
- **Permitted only inside a loop body**: `break` may appear only inside a `while`/`for` loop body
  (including nested blocks/if/match statements within the body); using it outside a loop is a
  compile-time error (E1102 `'break' outside of a loop`)
- **Does not affect termination proofs**: `break` does not participate in termination reasoning—it
  provides neither a measure nor a decreasing step for one; the loop's termination obligation is
  independent of `break` and is triggered by refinement types (see
  [type-system §8.5](type-system.md#85-terminates终止测度谓词)).
- **Borrowing semantics**: The control-flow edge of `break` participates in the structural cutoff of
  RFC-009a's reverse-BFS liveness analysis (the exited iteration does not participate in back-edge
  liveness derivation)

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
    j = j + 1                  // Executes here after every outer iteration
}
```

### 3.5 continue Statements

```
ContinueStmt::= 'continue'
```

**Semantics**: Skips the remaining statements in the current iteration and proceeds directly to the
next iteration of the innermost enclosing loop—`while` reevaluates its condition, while `for` takes
the next element.

- **Affects only the nearest level**: Same as `break`; there are no labels
- **Permitted only inside a loop body**: Using it outside a loop is a compile-time error (E1102)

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
| End       | The loop body ends, and the binding is destroyed                                                   |

**Key point**: After each iteration ends, the binding created during that iteration is destroyed.
The next iteration uses an entirely new binding, wholly unrelated to the previous iteration's
binding.

#### 3.9.2 Difference Between for and for mut

| Syntax              | Loop Variable Mutability | Description                                     |
| ------------------- | ------------------------ | ----------------------------------------------- |
| `for i in 1..5`     | Immutable                | The binding cannot be modified in the loop body |
| `for mut i in 1..5` | Mutable                  | The binding may be modified in the loop body    |

```yaoxiang
// Valid: a new value is bound each iteration, so no modification is needed
for i in 1..5 {
    print(i)  // Reads i's value
}

// Invalid: an immutable binding cannot be modified
for i in 1..5 {
    i = i + 1  // Error: cannot modify an immutable binding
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
// Invalid: i has already been declared in the outer scope
i = 10
for i in 1..5 {
    print(i)
}

// Valid: use a different variable name
i = 10
for j in 1..5 {
    print(j)
}
```

This rule applies to all code blocks; see [4.3 Shadowing Rules](modules.md#43-遮蔽规则).

#### 3.9.4 Comparison with Other Languages

| Language | for-Loop Variable Semantics                                  |
| -------- | ------------------------------------------------------------ |
| YaoXiang | Binds a new value on each iteration                          |
| Rust     | Modifies the same variable (requires `mut`)                  |
| Python   | Modifies the same variable (does not require `mut`)          |
| C/C++    | Modifies the same variable (requires a pointer or reference) |

**Design rationale**: YaoXiang adopts binding semantics because:

1. **It better matches natural semantics.** In natural language, “for each element x in a set” means
   that each x is an independent entity. YaoXiang's `for i in 1..5` reads as “for each i from 1
   through 5,” where i is a completely new binding on each iteration, consistent with human
   intuition.

2. **It prevents accidental modification.** The default immutable binding semantics make it
   impossible to modify the loop variable accidentally. There is no need to worry that some
   assignment such as `i = ...` somewhere in a complex loop body will introduce a difficult-to-trace
   bug.

3. **High-performance solutions remain accessible.** When reuse of a variable across iterations is
   genuinely needed—for example, for an accumulator or cache—using a `for mut` declaration switches
   to mutable-binding semantics. This is clearer than implicit shared state: the intent is expressed
   explicitly in the syntax rather than hidden in runtime behavior.

### 3.10 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' Expr (',' Expr)* '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' 'mut'? Identifier 'in' Expr '{' Expr '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
```

**spawn block**: Explicitly declares a concurrency region; the expressions within the block execute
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

- When the block body references an outer variable = **Move value capture**: The value is
  snapshotted into the closure environment at the spawn creation point, and the body reads it
  through the environment (LoadUpvalue)
- **Primitives** (Int/Float/Bool/Char) are copied, and the outer variable is unaffected
- **Handle types** (Struct/String/List, etc.) are snapshotted = the handle is copied and the
  underlying object is shared; under the Embedded runtime (the default), the same thread and heap
  are used, so the handle remains valid
- Sharing between multiple tasks requires an explicit `ref` (§2.13; the compiler automatically
  selects Rc/Arc)
- A `return` inside the block also captures referenced outer variables

```yaoxiang
t1 = 1 + 1
t2 = 2 + 2
result = spawn {
    return t1 + t2    // t1/t2 are captured by value; result == 6
}
```

---

### 3.11 Program Entry Point and Top-Level Statements

From the compiler's perspective, a source file has two possible roles, **determined by whether
`yaoxiang.toml` exists**:

| Role       | Determination                                       | Program Body                                                                        |
| ---------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Script** | A single file run directly, without `yaoxiang.toml` | **Top-level statements** (executed in written order); `main` is an ordinary binding |
| **Bin**    | `yaoxiang.toml` exists                              | **The `main` function**; top-level executable statements are prohibited             |

#### Script: Top-Level Statements Are the Program

Without a manifest, the file is a “script,” and **top-level statements execute in written order**
(top-level **binding initialization** as a whole occurs first; see
“[Top-Level Binding Initialization](#top-level-binding-initialization)” below):

```yaoxiang
use std.io
io.println("hello")          // Executes directly
x: Int = { 42 }              // Top-level binding: initialized at runtime
io.println(x)                // 42
```

In this mode, `main` is **not special**—it is merely an ordinary binding. To run `main`, it must be
invoked explicitly:

```yaoxiang
use std.io
main: () -> Void = { io.println("only runs if called") }

main()                       // ← This line is required
```

> **Why is `main` not invoked automatically?** The top-level statements are already the program
> body. If `main` were also invoked implicitly, a script that explicitly writes `main()` would
> execute twice. The two rules cannot coexist, so Script mode has only one execution entry point:
> the “top-level statements.”

The top level likewise **must not use `return`**: the Script top level is the module initialization
layer and has no function boundary to exit (RFC-010a Rule 2), so it reports compile-time
`E1109`—rather than silently terminating initialization at runtime and skipping the remaining
top-level statements. To end a section of top-level logic early, place it in a function and control
it at the call site.

#### Bin: `main` Is the Entry Point

When a manifest exists, the file is an “executable target.” In this case:

- A binding named `main` **must** be defined, and its value may be either a value or a function
  (#388 decision: the entry point is determined by the existence of the binding—functions are
  already values, and the two differ only in evaluation strategy): a function `main` is called with
  zero arguments at entry; a value `main` is evaluated during initialization
- Top-level executable statements are prohibited—the program body is `main`

```yaoxiang
main: () -> Void = {
    print("hello")
}
```

A value `main` is equally valid—evaluating it during initialization executes it, and evaluation
occurs within the initialization sequence (in global-binding topological order, with independent
bindings ordered by source order):

```yaoxiang
main = {
    print("hello")
}
```

A missing `main` is a compile error (when there is no `main`, all functions are unreachable). An
uncallable value `main` (such as `main: Int = 5`) is valid but has no observable effect—analogous to
Rust's empty `fn main() {}`.

> **Library files**: Files imported by other files through `use`, or files referenced by
> `[lib].path` / `[exports]`, do not require `main`—they are not program entry points.

#### Top-Level Binding Initialization

A top-level binding's initialization value is **evaluated at runtime** and is not required to be a
compile-time constant:

```yaoxiang
answer: Int = { 42 }              // Block value
inc: (Int) -> Int = (x) => x + 1
computed: Int = inc(41)           // Function call
```

Initialization executes in **dependency order**, independently of written order (dependencies are
initialized first; independent bindings follow declaration order):

```yaoxiang
derived: Int = base * 3           // References base, which is declared later
base: Int = 7                     // Initialized first (topological sorting)
```

Furthermore, **all binding initialization occurs before any top-level statement executes**—side
effects in binding initializers occur before those in any top-level statement, regardless of how the
two are interleaved when written:

```yaoxiang
print("a")                        // Executes later
x = { print("b") }                // Executes first (binding initialization as a whole occurs first)
print("c")                        // Output order: b, a, c
```

A cyclic dependency is a compile error (the compiler lists the names in the cycle):

```yaoxiang
a: Int = b + 1
b: Int = a + 1                    // Error: a → b → a
```

> **Design basis**: RFC-029f (file-role model) and RFC-010a Appendix D (block-binding adjudication).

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
entirely under RFC-029g and reverted to an ordinary identifier. Literal reserved words `true` /
`false` / `void` are described in §1.4.1; the meta type name `Type` and built-in type names `Void` /
`Never` / `Int` / `Float` / `Bool` / `Char` / `String` are described in §1.4.3.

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

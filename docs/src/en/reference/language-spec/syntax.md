# Syntax Specification

This document defines the syntax specification of the YaoXiang programming language, including
lexical structure, grammar rules, and operator precedence.

---

## Chapter 1: Lexical Structure

### 1.1 Source Files

YaoXiang source files must use UTF-8 encoding. Source files usually use the `.yx` extension.

### 1.2 Lexical Token Categories

| Category   | Description                                | Examples                  |
| ---------- | ------------------------------------------ | ------------------------- |
| Identifier | Starts with a letter or underscore         | `x`, `_private`, `my_var` |
| Keyword    | A reserved word predefined by the language | `use`, `mut`, `and`       |
| Literal    | A fixed value                              | `42`, `"hello"`, `true`   |
| Operator   | An operator symbol                         | `+`, `-`, `*`, `/`        |
| Delimiter  | A syntactic delimiter                      | `(`, `)`, `{`, `}`, `,`   |

### 1.3 Keywords

YaoXiang has **17 keywords** (`keyword_from_str` in `src/frontend/core/lexer/state.rs`, each
corresponding one-to-one to a `TokenKind`):

```
use     spawn   ref     mut
if      else    match   while   for
in      return  break   continue
as      unsafe  and     or
```

`and` / `or` are **keywords** for logical AND / OR (Zig-style; `and` has higher precedence than
`or`, see levels 10–11 in §2.2); unary negation is the symbol `!`, orthogonal to them.

These keywords have special meanings in every context and cannot be used as identifiers.

> **`type` is no longer a keyword** (RFC-010): use the `Name: Type = { ... }` notation to define a
> type. Both `keyword_from_str` and the header of the `TokenKind` enum
> (`src/frontend/core/lexer/tokens.rs`) are annotated with “RFC-010: 'type' keyword removed”.
>
> **`pub` is no longer a keyword** (RFC-029g, accepted 2026-10-02): the language has no visibility
> mechanism, and `pub` has been removed wholesale from the lexer, AST, type checker, dead-code
> exemptions, formatter, and LSP ([RFC-029g](../../rfc/accepted/029g-remove-pub-and-auto-bind.md)).
> It is now an ordinary identifier—the old form `pub x = 1` reports E1001 as an undefined name. All
> top-level bindings are importable by default, and modifiers make no difference to visibility
> ([RFC-029](../../rfc/accepted/029-module-semantics.md)).

### 1.4 Reserved Words

YaoXiang's “reserved words” fall into three layers, recognized at different stages by the parser and
type checker:

#### 1.4.1 Literal Reserved Words

The parser has dedicated tokens for the following literal identifiers, which cannot be used as
ordinary identifiers:

| Identifier | Owning Type | Description                                                                                                   |
| ---------- | ----------- | ------------------------------------------------------------------------------------------------------------- |
| `true`     | Bool        | Boolean true value                                                                                            |
| `false`    | Bool        | Boolean false value                                                                                           |
| `void`     | Void        | Void literal (Unit value). Lowercase `void` is a value literal; uppercase `Void` is a type name (see §1.4.3). |

> **`Type` is not at this layer**: it has **no** dedicated `TokenKind` (the `TokenKind` enum in
> `src/frontend/core/lexer/tokens.rs` does not contain it, and `keyword_from_str` has no
> corresponding branch). The parser treats it as an ordinary identifier, while the type checker
> recognizes it as a meta type in type position. Therefore, `Type` can be shadowed by a local
> binding in expression position. It is a **meta type name**, not a keyword.

#### 1.4.2 Variant Names

The parser recognizes variant names in **pattern** contexts (bare names are adjudicated according to
the scrutinee type's variant set; see §2.8). In **expression** contexts, constructing a variant
requires type qualification—`Result(Int, String).ok(5)`, `Option(T).some(v)`, `Color.green()`
(RFC-010 record types and types: a variant constructor is a function-typed field in a type
definition; the bare name `ok(5)` is not a constructor call).

| Variant Name | Owning Type | Description                             |
| ------------ | ----------- | --------------------------------------- |
| `some(T)`    | Option      | Construction of an Option value variant |
| `ok(T)`      | Result      | Result success variant                  |
| `err(E)`     | Result      | Result error variant                    |

#### 1.4.3 Built-in Type Names

The type checker pre-registers the following type names, allowing them to be used in type positions
without an import. The parser treats them as ordinary identifiers—**they are not reserved words and
can be shadowed by local bindings (not recommended)**.

| Type Name | Logical Correspondence | Description                                                                                                                                           |
| --------- | ---------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Void`    | ⊤ (true/Unit)          | A zero-field product type with exactly one inhabitant (the `void` literal; see §1.4.1)                                                                |
| `Never`   | ⊥ (false/empty type)   | A type with zero variants and zero inhabitants. No expression can produce a `Never` value. `Never <: T` holds for every `T` (principle of explosion). |
| `Int`     | —                      | Signed integer                                                                                                                                        |
| `Float`   | —                      | Floating-point number                                                                                                                                 |
| `Bool`    | —                      | Boolean value: `true` / `false`                                                                                                                       |
| `Char`    | —                      | Unicode character                                                                                                                                     |
| `String`  | —                      | String                                                                                                                                                |

### 1.5 Identifiers

Identifiers begin with a letter or underscore; subsequent characters may be letters, digits, or
underscores. Identifiers are case-sensitive.

Special identifiers:

- `_` serves as a placeholder, indicating that a value is to be ignored.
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
Array       ::= '[' Expr (',' Expr)* ']'   // A literal resolves to a fixed-length array when the target type is annotated as Array(T, N)
```

> **A dictionary literal requires at least one key-value pair**: `{}` is **not** an empty
> dictionary—it is an empty block (value `Void`; see [§2.9](#_2-9-block-expressions)). Use the
> constructor `dict.new()` for an empty dictionary:
>
> ```yaoxiang
> empty = dict.new()                  // ✅ Empty dictionary
> d = { "a": 1 }                       // ✅ Dictionary literal
> wrong = {}                           // ❌ Not a dictionary; an empty block (Void)
> ```
>
> **The criterion is the content**: The `Dict` grammar requires at least one `String ':' Expr`.
> Since `{}` has no content to inspect, it takes the zero form of the block structure. Non-empty
> forms are self-describing through their content (`{ "k": v }` has a key-value pair →
> dictionary)—the same principle as `f = { 5 }` being an `Int` value rather than a function: **the
> type is determined by the content**.

> Set has no literal grammar and no runtime representation—when a set type is required during type
> planning, complete it following the Dict pattern (std.set + HeapValue::Set). The resolution of
> List/Dict literals is determined by the contextual type annotation: a bare literal and a `List(T)`
> annotation both resolve to a growable list. The growable list has a single type-level name,
> `Vec(T)`; a `List(T)` annotation is normalized by source name and resolves to the same type-level
> target as `Vec(T)`. An `Array(T, N)` annotation applied directly to a literal resolves it to a
> fixed-length array. Implicit List→Array conversion is prohibited.
>
> Array literal semantics:
>
> - The number of elements must equal N; otherwise, report compile-time E1002. An empty literal with
>   a nonzero N is likewise rejected.
> - Every element type must be compatible with T; otherwise, report compile-time E1002.
> - Grammar forms of N: an integer literal (possibly negative), a constant name, or a constant
>   expression beginning with a reference to a compile-time value parameter and continuing with
>   infix arithmetic (such as `2+3`, `N+1`). Its folded value participates in count validation
>   (`2+3` has the same shape as `5`).
> - Parse-time rejection: float/string seeds (E0010) and incomplete expressions (such as `2+`,
>   E0012); an identifier followed by `(` follows the constructor type path—a function call cannot
>   serve as a type-position argument (E1003).
> - When N is a symbolic constant (such as the function `const` parameter in `Array(Int, n)`), count
>   validation is deferred to the refinement type stage.
> - In v1, nested array literals (`Array(Array(Int,2),2) = [[1,2],[3,4]]`) are rejected at compile
>   time and require explicit construction layer by layer; recursive resolution is deferred to a
>   later version.

#### 1.6.5 List Comprehensions

```
ListComp    ::= '[' Expr ( 'for' Identifier 'in' Expr ( 'if' Expr )? )+ ']'
```

> **#401 (implementation completion)**: `if` filters and multiple generator clauses are implemented
> as of this version. The previous grammar was written as `(',' Expr)* ('if' Expr)?`, with no
> implementation corresponding to it (neither additional comma-separated expressions nor multiple
> generators were supported), and the parser omitted `if` filters entirely (after parsing the
> iterable, it expected `']'` and reported `E0010 Expected RBracket, found KwIf`). The semantics now
> follow common industry practice: there must be one or more generator clauses, expanded as nested
> loops; each clause may carry at most one `if` filter, whose condition must be `Bool` (a non-Bool
> condition reports `E1054`). The iterable/condition of later clauses may reference iteration
> variables bound by earlier clauses.

> **Tightened behavior (migration record)**: The iteration variable grammar was already
> `'for' Identifier 'in'`, but the old implementation ran the full Pratt parser for the
> pattern—after `'in'` was registered as an infix operator, `x` would swallow `in items` as a
> membership expression. After the fix, a non-identifier pattern fails to parse directly and no
> longer falls back to `_` as the old implementation did (silently swallowing the error). Affected
> forms: syntax such as `[x for (a, b) in pairs]`, which previously parsed, now reports an error.
> This form never had defined behavior (the variable was always `_`), so tightening it is correct
> and entails no semantic migration cost.

#### 1.6.6 Membership Tests

```
Membership  ::= Expr 'in' Expr
```

> `in` is a binary relation operator that returns `Bool`—`true` for a match and `false` for no
> match, without reporting an error. The semantics are split: `[]` asserts existence and retrieves a
> value (failure reports an error), whereas `in` asks whether something exists (a non-match is a
> normal `false`). Right-hand operand coverage: List / Array / Dict (key set) / Tuple / String
> (substring) / Range (interval). `in` is a first-class Horn predicate and serves as the foundation
> for compile-time provable propositions during refinement type checking. (Set is excluded from the
> right-hand operand list—Set has no runtime representation; see §1.6.4.)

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

> **Unary prefix operators** (`!` `-` `+`) bind tightly: they rank below call and member access but
> above all binary operators. Therefore, `!a == b` is equivalent to `(!a) == b` (Zig-style
> semantics). `!` is a purely unary operation, does not participate in short-circuit control flow,
> and is orthogonal to the `and`/`or` keywords (which short-circuit; RFC-010 is authoritative).

> **Range binding strength**: `..` has binding strengths (6, 7)—left 6 is lower than addition (7),
> while right 7 consumes addition but not another `..` at the same level. Comparison before and
> after the change:
>
> | Expression   | Before the change (level 1, right-associative)                                                                          | After the change ((6,7), left-associative)                               |
> | ------------ | ----------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------ |
> | `x in 1..10` | `x in 1..10` (`in` has right operand level 4, while `..` at level 1 cannot consume it, so it cannot actually be parsed) | `x in (1..10)`—the interval is the entire right operand of `in`          |
> | `0..n+2`     | `(0..n)+2` (right-associativity trap: the upper bound is swallowed, causing `for` loops to report E3004 directly)       | `0..(n+2)`—the upper bound is an arithmetic expression                   |
> | `a == b..c`  | `a == (b..c)` (`..` at level 1 < `==` at level 3, so it is naturally grouped as a whole)                                | `a == (b..c)`—**semantics unchanged**; `..` still ranks above comparison |
> | `1..2*3`     | `(1..2)*3`                                                                                                              | `1..(2*3)`—the upper bound is an arithmetic expression                   |
> | `a..b..c`    | `a..(b..c)` (a meaningless right-associative chain of nested Ranges)                                                    | `(a..b)..c`—**step form** (`c` is the step size)                         |
>
> The net effect is that the compound upper bound `for i in 0..n+2` changes from “parses
> successfully but reports E3004” to “directly usable”; `x in 1..10` changes from “cannot be parsed”
> to “interval check”; and `a..b..c` changes from “meaningless nesting” to “step component”. Level 6
> falls between `+` (level 5) and `<<` (level 7), following mathematical convention: an interval is
> a tightly binding construct, and its upper bound is naturally a complete arithmetic expression.

### 2.3 Function Calls

```
FnCall      ::= Expr '(' ArgList? ')'
ArgList     ::= Expr (',' Expr)* (',' NamedArg)* | NamedArg (',' NamedArg)*
NamedArg    ::= Identifier '=' Expr
```

Named arguments use `name = value` (RFC-010 §Function Definitions, RFC-011 §Constructor Forms).
Positional arguments must precede named arguments; parameters specified by name may appear in any
order among the named arguments:

```yaoxiang
add: (a: Int, b: Int) -> Int = a + b

add(3, 5)          // Positional
add(a = 3, b = 5)  // Named
add(b = 5, a = 3)  // Any order
add(3, b = 5)      // Mixed, with positional arguments first
```

An incorrect name for a named argument reports **E1014**. A positional argument and named argument
occupying the same formal parameter slot, or a positional argument appearing after a named argument,
reports **E1111**. Naming the same formal parameter twice reports **E1015**. A mismatched argument
count reports **E1010** (see RFC-013 for the error code table).

**Unnamed parameters and named arguments**: A signature parameter position permits a bare type form
(`mk: (Int, Int) -> Int`), which is an **unnamed typed parameter**—type constraints apply
positionally, while the name belongs to the implementation (provided by the lambda header; see the
shorthand rules in [RFC-007](../../rfc/accepted/007-function-syntax-unification.md)) and does not
enter the contract. An unnamed parameter cannot be referenced by a named argument (there is no name
to reference) and can only be passed positionally. To place a name in the contract, write
`mk: (a: Int, b: Int) -> Int`. A bare identifier must be a declared type; failure to resolve the
type reports an error (see [type-system §3.5](type-system.md#35-函数类型)).

**Named parameters in reverse: the name enters the contract, and the declaration is authoritative**.
The parameter names in an implementation header (the parameter list after `=>`) are merely local
names within the body and are bound **by position**—if `f: (a: Int) -> Int = (b) => b` uses `b` in
its implementation header, calls still use `f(a = 7)`. Type annotations in the implementation header
serve only for comparison and report **E1011** when they disagree with the declaration. If the
implementation header has more parameters than the declaration has runtime parameter slots, report
**E1112** (`f: () -> Int = (a: Int) => a`)—in both cases, the declaration is authoritative. The
reverse—an implementation that omits a parameter—does not report an error: the type layer checks
against the declared arity, but a slot omitted by the implementation has no runtime slot, and
arguments landing in that slot are discarded on the IR side (see the gap registry in
[type-system §3.5](type-system.md#35-函数类型)).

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
> types implementing the `Index` interface dispatch to their `index` method (instantiating
> `Index(Grid, Int, Float)` in the type body and adding a `Grid.index` method); ③ the positional
> binding form `f[0]` from RFC-004 exists only in binding declarations and is not part of this
> grammar. The key of a multidimensional index `a[0, 1]` is packed as a tuple. Other types that do
> not implement `Index` are rejected at the type layer.

### 2.6 Type Casts

```
TypeCast    ::= Expr 'as' TypeExpr
```

> **Implementation status (a pre-existing gap, not introduced in this version)**: The preceding text
> defines only the grammar and precedence (§2.4 level 2); the semantics have not been implemented.
> Independently verifiable facts: ① Parsing: the `KwAs` infix arm in `parser/pratt/led.rs:81`
> produces `ast::Expr::Cast`; ② Type checking: `typecheck/inference/expressions.rs:3847-3853`
> performs only a **silent reannotation** for `Expr::Cast`—`let _ = self.infer_expr(expr)?;`
> discards the inner result and then directly returns the `MonoType` of `target_type`; ③ There is
> **no** convertibility validation anywhere in the repository, nor any corresponding diagnostic code
> (`util/diagnostic/codes/` has no cast entry); ④ `ir_gen` generates no instructions
> (`middle/core/ir_gen.rs` only obtains the span and free variables of `Expr::Cast` at `:5111` /
> `:5918` / `:9381`—the first two are the `get_expr_span` / `expr_span` span arms, and the third is
> `collect_free_vars_expr`; none of the three emits instructions); ⑤ Consequently, `x as Int`
> currently neither reports an error nor produces any runtime conversion.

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
RangePattern ::= ('-')? Literal '..' ('-')? Literal   // Endpoints may have a negative sign prefix; negative values are normalized—see the "Range Patterns" note below
```

> **Arm arrows and separators**: Arms use `->`; `=>` is used only for lambdas. Arms are separated by
> newlines or `,`—the same rule as “newline or `;`” for statements
> ([RFC-038](../../rfc/accepted/038-statement-termination.md)).

> **Variant-set requirement for variant destructuring** (RFC-010b): `EnumPattern` (`ok(v)`,
> `some(x)`, etc., where variant names are adjudicated by the scrutinee) requires the scrutinee's
> type to be a **sum type with a present variant set**. A variant set enters the checker only
> through a type definition or a `use` import. `Result`/`Option` are defined by
> `std.result`/`std.option`, so `use std.result` / `use std.option` must appear before use
> (whole-module and grouped `use std.{...}` forms have equal standing); otherwise, variant
> destructuring reports E1002. Exhaustiveness determination follows the same source: a fallback arm
> is exempt from exhaustiveness; without one, the entire variant set is checked. For the criteria
> covering fallback patterns and complete variant coverage, see RFC-010b §Exhaustiveness and
> Reachability—`some(5)` covers only the value 5 and does not count toward coverage of the `some`
> variant.

> **Pattern bindings, or-patterns, and guards** (RFC-010b):
>
> - **Binding**: A bare identifier in a pattern introduces a **new name**—it is neither a comparison
>   nor an assignment. The name is visible **within the arm**, shadows an outer variable of the same
>   name, and expires upon leaving the arm. The discriminant (`ok` in `ok(v)`) is adjudicated by
>   lookup against the scrutinee's variant set; a bare name that is not found is a binding.
> - **Or-pattern**: `p1 | p2` tries alternatives in order; if a non-final alternative fails, the
>   next is tried, and if the final alternative fails, control falls through to the next arm. Every
>   alternative must bind **the same set of names**, otherwise report E1033. A binding with the same
>   name exists only once at the arm level, and the arm body necessarily reads the value written by
>   the matching alternative.
> - **Guard**: After a pattern matches, the `if` condition is evaluated; pattern bindings are
>   visible to the condition. The condition must produce `Bool`; if it is false, control falls
>   through to the next arm. A guarded arm **does not count toward exhaustiveness coverage** (the
>   guard may not match), but a duplicate variant arm with a guard is reachable (it refines a
>   preceding arm).
> - **Diagnostics**: A missing arm reports E1030, an unreachable arm reports E1031, a duplicate
>   binding within the same pattern reports E1032, inconsistent or-pattern bindings report E1033,
>   and a struct pattern missing a field reports E1034; see the
>   [error code reference](../error-code/E1xxx.md) for the code table and messages.
>
> **Range patterns** (issue #405): `lo..hi` is a **closed-interval test**—over the Int domain,
> `x matches lo..hi ⟺ lo <= x <= hi`; both 80 and 89 match `80..89`. The endpoints must be **integer
> literals** (a negative sign prefix is normalized to a negative value, such as `-5..-1`). Other
> literal types (Float/Bool/String/Char) are syntactically valid but rejected by the type checker
> (E1002; the first version does not support Float ranges). An identifier endpoint in a pattern
> position is a binding name with no test semantics and is rejected by the syntax layer (E0010).
> When both endpoints are decidable at compile time, a reversed range (`lo > hi`) is empty, never
> matches, and is reported as unreachable (E1031). A duplicate range arm with the same endpoints
> likewise reports E1031.
>
> Exhaustiveness interaction: range patterns belong to the same category as literal
> patterns—**checked, partially covering, and non-fallback**. The Int value domain is open, so a
> range arm cannot be exhaustive. A match with a range arm still requires a wildcard/identifier arm
> as a fallback (E1030). A range arm may appear as an or-pattern alternative and may have a guard (a
> failed guard falls through to the next arm, consistent with existing guard rules).
>
> **Semantic separation from §2.12 Range expressions**: A pattern-position `lo..hi` does not
> construct a Range value; it only performs branch selection, and its endpoints have closed-interval
> semantics. An expression-position `a..b` (`for` iteration, `in` interval checks, and Range as a
> first-class value) retains its half-open interval semantics. The separation between the two `..`
> semantics is intentional: a pattern is a selection predicate over a discrete value domain, whereas
> an expression is a notation for constructing an iteration sequence.

### 2.9 Block Expressions

```
Block       ::= '{' Stmt* Expr? '}'
```

> **Statement termination rules**: The separation and newline behavior between Stmt elements (`;` as
> explicit separation, newline termination, continuation exceptions, and line-leading `(`/`[` never
> being merged) is defined by [RFC-038](../../rfc/accepted/038-statement-termination.md). **Adjacent
> statements without a separator are a syntax error.** The same rule (newline or explicit separator)
> applies to match arms (see §2.8).

#### 2.9.1 The Three Forms of `{`

In expression position, `{` has exactly three interpretations, determined once by its **content**:

| Form                   | Notation          | Type                 | Example          |
| ---------------------- | ----------------- | -------------------- | ---------------- |
| **Empty block**        | `{}`              | `Void`               | `x: Void = {}`   |
| **Dictionary literal** | `{ "k": v, ... }` | `Dict(K, V)`         | `d = { "a": 1 }` |
| **Block**              | `{ Stmt* Expr? }` | Tail expression type | `y = { 1 + 1 }`  |

**Decision order**:

1. `{}` (no content) → **empty block**, value `Void`
2. The first element is a `String ':' Expr` key-value pair → **dictionary literal**
3. Otherwise → **block**, whose value is given by the tail expression

> **Why `{}` is not an empty dictionary**: The “emptiness” of an empty dictionary cannot be
> self-describing (it could be either `Dict(K, V)` or an empty block), while the dictionary grammar
> [§1.6.4](#_1-6-4-collections) requires at least one key-value pair. When there is no content to
> inspect, it takes the zero form of the block structure. This is consistent with `unsafe {}` /
> `spawn {}` and introduces no special case. Use `dict.new()` for an empty dictionary.
>
> **Why functions require annotations**: `f = { stmt }` is a **value** (the tail expression's type),
> not a function. To define a function, specify an Fn annotation: `f: () -> Int = { 5 }`. This
> follows the same principle as dictionaries: **the type is determined by the content**, not by
> whether an annotation exists. (See Appendix D of
> [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md).)

**Unified semantics**: The value of every `{}` block is given by its **tail expression**, and
`return` is a `Never`-typed nonlocal exit.

| Block Type    | Value Exit      | Empty Block `{}` |
| ------------- | --------------- | ---------------- |
| Ordinary `{}` | Tail expression | `Void`           |
| `unsafe {}`   | Tail expression | `Void`           |
| `spawn {}`    | Tail expression | `Void`           |

**Core principles** (see [RFC-010a](../../rfc/accepted/010a-tail-expression-and-return.md) for
details):

- **A block's value = its tail expression** (the last expression); there is one exit and no
  exceptions.
- When the final item is an **assignment statement**, the block value is `Void`; to obtain `Void`
  explicitly, write `Void`.
- **`return` exits the nearest function boundary** (passing through every block; it does not “return
  to the block”) and has type `Never`. `Never <: T` holds for every type (principle of explosion),
  so it may occur in any return type position. The module initialization layer (Script top level)
  has no function boundary, so `return` is rejected at compile time there (`E1109`; see §3.11).
- The expression form `= expr` directly yields a value.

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

`name = { ... }` may be either a function definition (RFC-007 “Simplest Empty-Parameter Form”) or a
block-value binding. The decision is based on **annotation first, function by default** (RFC-010a
Appendix D):

| Case                                  | Result          | Example                            |
| ------------------------------------- | --------------- | ---------------------------------- |
| The value is a Lambda (`=>`)          | Function        | `f = () => 5` → `f()` = 5          |
| The annotation is a function type     | Function        | `f: () -> Int = { 5 }` → `f()` = 5 |
| The annotation is a non-function type | **Block value** | `x: Int = { 5 }` → `x` = 5         |
| No annotation                         | Function        | `f = { 5 }` → `f()` = 5            |

**The annotation is the type**: `x: Int = ...` declares that `x` is an `Int`, so `{ ... }` evaluates
to an `Int`; `f: () -> Int = ...` declares that `f` is a function, so `{ ... }` is a function body.

To evaluate `{ ... }` immediately, **write the target type**; no new syntax is required:

```yaoxiang
// Block value: evaluated immediately
x: Int = {
    y = 5
    y            // x = 5
}

// Function: defaults to a function without an annotation
f = { 5 }        // f() = 5
```

#### Nested Function Types: Curried or Returning a Function?

There are two interpretations for a nested function type on the right-hand side of `->`,
distinguished by **parentheses** (RFC-004):

| Form                            | Meaning                | Invocation               |
| ------------------------------- | ---------------------- | ------------------------ |
| `(a: Int) -> (b: Int) -> Int`   | **Curried**            | `f(1)(2)`                |
| `(a: Int) -> ((b: Int) -> Int)` | **Returns a function** | `g(1)` yields a function |

The basis is: **the annotation is the type**. `g: (a: Int) -> ((b: Int) -> Int)` declares that
`g(1) : (b: Int) -> Int`, so `g(1)` must **be** that function, rather than “the next set of
parameters.”

```yaoxiang
// Curried: two parameter groups supplied layer by layer
add: (a: Int) -> (b: Int) -> Int = { a + b }
add(1)(2)        // → 3

// Returning a function: the outer group returns the function
adder: (n: Int) -> ((x: Int) -> Int) = (x) => x + n
adder(10)(5)     // → 15
h = adder(10)    // The returned function can be stored in a variable or passed around
```

Every nested `Fn` without parentheses is curried (including RFC-011's type-parameter form):

```yaoxiang
identity: (T: Type) -> (x: T) -> T = (x) => x   // Curried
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

The parameters in a lambda header must be **named**: the name is the only way to refer to a
parameter within the body. A bare type item belongs only to the signature position, while the name
is supplied by the lambda header—the two signature parameter forms and ownership of names are
described in [type-system §3.5](type-system.md#35-函数类型).

### 2.11 Error Propagation Operator

```
ErrorPropagate ::= Expr '?'
```

The `?` operator is a postfix operator with the same precedence as `.`. For the `Result(T, E)` type:

- When `Ok(v)`, extract the value `v` and continue execution.
- When `Err(e)`, propagate the error upward (`return Err(e)`).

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

`..` creates a Range value (Range is a first-class value, not syntactic sugar).

```yaoxiang
for i in 0..10 { print(i) }
slice = array[0..5]

// Range is a value: it can be bound, passed, and tested for membership
r = 1..10
assert.assert(5 in r, "membership")
for i in r { print(i) }

// Step form (third component, default 1)
for i in 0..10..2 { print(i) }  // 0, 2, 4, 6, 8
for i in 10..0..(-2) { print(i) }  // 10, 8, 6, 4, 2
```

> **Step semantics**: In `a..b..c`, `c` is the step size. The literal `c = 0` is rejected at compile
> time; a dynamic `c` receives a runtime zero check (E6001 family; promoted to Result after the
> error system is implemented). `c < 0` is valid, and the interval direction reverses with its sign
> (`10..0..(-2)` descends).
>
> **Pattern-position separation**: A match range pattern `lo..hi` (§2.8) does not construct a Range
> value; its endpoints use closed-interval selection semantics. The expression-position `a..b` in
> this section retains its half-open interval semantics.

### 2.13 ref Expressions

```
RefExpr     ::= 'ref' Expr
```

`ref` creates shared ownership. The compiler automatically selects Rc (single task) or Arc
(cross-task), so users do not need to concern themselves with implementation details.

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

- Types and raw pointer operations are permitted in `unsafe {}`.
- A returned type is available outside `unsafe {}`.
- Accessing the type's fields requires unsafe permission.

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
- An inner scope can access variables from outer scopes.
- An outer scope cannot access variables from an inner scope.
- Variable declarations follow the “assignment-first” principle.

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

- `x = value`: searches outward through the scope chain for x; if found, assigns to it, and if not
  found, declares a new binding.
- `mut x = value`: explicitly declares a new mutable binding and prohibits the same name in an outer
  scope.
- Within the same scope, any name may be declared only once.

> **Detailed definition**: See the [module system specification](modules.md#第四章作用域) for the
> complete scope rules, variable declarations, and shadowing mechanism.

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

The elements of the right-hand value are bound by position to the pattern. Bare identifiers in the
pattern introduce **new names** (following the same rule as match patterns); they are neither
comparisons nor assignments to existing names. The right-hand value's arity must match the arity of
the destructuring pattern.

```yaoxiang
(a, b) = (1, 2)
```

### 3.3 return Statements

```
ReturnStmt  ::= 'return' Expr?
```

**Semantics**: `return` is a **nonlocal exit** that exits the nearest **function boundary** (passing
through every block—including `if` / `while` / `for` / `match` / bare blocks / `spawn` / `unsafe`)
and hands the value to the caller. It does **not** “return to the block.”

**Type**: `return e : Never` (`e : T`). `Never <: T'` holds for every `T'` (principle of explosion;
see [type system §2.2](type-system.md)), so `return` may occur in any return type position without
requiring an additional constraint.

**Relationship with block evaluation**: A block's value is always its **tail expression** (see
§2.9). As a block, `{ return n }` has the value `n` and the type `Never`; at the same time, `return`
exits the function. **Both facts hold simultaneously**, coexisting through the principle of
explosion.

Together, `return` and tail expressions make “early return” possible without requiring `return` to
specifically target a function—see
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

**Semantics**: Immediately terminates the innermost enclosing `while`/`for` loop, and control
continues after that loop's body.

- **Exits only the nearest level**: `break` always applies to the innermost loop containing it. To
  break out of multiple levels in nested loops, extract the inner loop into a function and use
  `return`, or use a flag (break/continue do not carry labels; if loop labels are introduced in the
  future, their syntax will follow the RFC process and be decided together with the proof pipeline's
  multi-exit design).
- **Permitted only inside a loop**: `break` may appear only in a `while`/`for` loop body (including
  nested blocks/if/match within the body); using it outside a loop is a compile error (E1102
  `'break' outside of a loop`).
- **Does not affect termination proofs**: `break` does not participate in termination arguments—it
  provides neither a measure nor a decreasing step. A loop's termination obligation is independent
  of `break` and is triggered by refinement types (see
  [type-system §8.5](type-system.md#85-terminates终止测度谓词)).
- **Borrow semantics**: The control-flow edges of break participate in the structural cut used by
  RFC-009a's reverse BFS liveness analysis (the exited iteration does not participate in back-edge
  liveness derivation).

```yaoxiang
mut i = 0
while i < 10 {
    i = i + 1
    if i == 3 {
        break              // Control continues after the loop, with i == 3
    }
}

// Nested loops: break exits only the inner loop
while j < 3 {
    while k < 10 {
        if k == 2 { break }    // Terminates only the inner loop
    }
    j = j + 1                  // Executed after every outer iteration
}
```

### 3.5 continue Statements

```
ContinueStmt::= 'continue'
```

**Semantics**: Skips the remaining statements in the current iteration and proceeds directly to the
next iteration of the innermost enclosing loop—`while` reevaluates its condition, while `for`
obtains the next element.

- **Applies only to the nearest level**: As with `break`, it carries no label.
- **Permitted only inside a loop**: Using it outside a loop is a compile error (E1102).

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

| Iteration | Behavior of the Loop Variable                                                                                 |
| --------- | ------------------------------------------------------------------------------------------------------------- |
| 1st       | Creates a new binding `i = 1`, executes the loop body, and prints 1                                           |
| 2nd       | Creates a new binding `i = 2` (the previous binding has been destroyed), executes the loop body, and prints 2 |
| 3rd       | Creates a new binding `i = 3`, executes the loop body, and prints 3                                           |
| 4th       | Creates a new binding `i = 4`, executes the loop body, and prints 4                                           |
| End       | The loop body ends and the binding is destroyed                                                               |

**Key point**: After each iteration ends, the binding created during that iteration is destroyed.
The next iteration uses a completely new binding, which has no relationship to the previous
iteration's binding.

#### 3.9.2 Difference between for and for mut

| Syntax              | Loop Variable Mutability | Description                                     |
| ------------------- | ------------------------ | ----------------------------------------------- |
| `for i in 1..5`     | Immutable                | The binding cannot be modified in the loop body |
| `for mut i in 1..5` | Mutable                  | The binding can be modified in the loop body    |

```yaoxiang
// Valid: each iteration binds a new value, so no modification is needed
for i in 1..5 {
    print(i)  // Read the value of i
}

// Error: an immutable binding cannot be modified
for i in 1..5 {
    i = i + 1  // Error: an immutable binding cannot be modified
}

// Valid: use for mut to permit modifying the binding
for mut i in 1..5 {
    i = i + 1  // Modification is allowed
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

1. **It better matches natural semantics.** In natural language, “for each element x in a set” means
   that every x is an independent entity. YaoXiang's `for i in 1..5` reads as “for each i from 1
   through 5”; on every iteration, i is a completely new binding, which is consistent with human
   intuition.

2. **It avoids accidental modification.** The default immutable binding semantics means that the
   loop variable cannot be accidentally modified within the loop body. There is no need to worry
   that writing `i = ...` somewhere in a complex loop body will introduce a difficult-to-trace bug.

3. **High-performance solutions remain accessible.** When reuse between iterations is genuinely
   needed (for example, with an accumulator or cache), use a `for mut` declaration to switch to
   mutable binding semantics. This is clearer than implicit shared state: intent is expressed
   explicitly through syntax rather than hidden in runtime behavior.

### 3.10 spawn Statements

```
SpawnBlock  ::= '(' Pattern (',' Pattern)* ')' '=' 'spawn' '{' Expr (',' Expr)* '}'
SpawnFor    ::= Identifier '=' 'spawn' 'for' 'mut'? Identifier 'in' Expr '{' Expr '}'
SpawnStmt   ::= SpawnBlock | SpawnFor
```

**Spawn block**: Explicitly declares a concurrency region; the expressions in the block execute
concurrently.

```yaoxiang
(result_a, result_b) = spawn {
    parse(fetch("url1")),
    parse(fetch("url2"))
}
```

**Spawn loop**: A data-parallel loop.

```yaoxiang
results = spawn for item in items {
    process(item)
}
```

**Spawn blocks capture outer variables** (RFC-024 §2.3, value-capture semantics):

- A block body referencing an outer variable performs a **Move value capture**: the value is
  snapshotted into the closure environment at the spawn creation point, and the block body reads it
  through the environment (LoadUpvalue).
- For primitives (Int/Float/Bool/Char), the value is copied and the outer variable is unaffected.
- For handle types (Struct/String/List, etc.), the snapshot is a handle copy that shares the
  underlying object; in the Embedded runtime (the default), the same thread and heap are used and
  the handle remains valid.
- Sharing between multiple tasks requires an explicit `ref` (§2.13; the compiler automatically
  selects Rc/Arc).
- A `return` within the block that references an outer variable captures it in the same way.

```yaoxiang
t1 = 1 + 1
t2 = 2 + 2
result = spawn {
    return t1 + t2    // t1/t2 are captured by value; result == 6
}
```

---

### 3.11 Program Entry and Top-Level Statements

A source file has two roles from the compiler's perspective, **determined by whether `yaoxiang.toml`
exists**:

| Role       | Determination                                       | Program Body                                                                        |
| ---------- | --------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **Script** | A single file run directly, without `yaoxiang.toml` | **Top-level statements** (executed in written order); `main` is an ordinary binding |
| **Bin**    | `yaoxiang.toml` exists                              | The **`main` function**; top-level executable statements are not permitted          |

#### Script: Top-Level Statements Are the Program

Without a manifest, a file is a “script,” and **top-level statements execute in written order**
(top-level **binding initialization** runs as a whole first; see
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

main()                       // ← This line must be written
```

> **Why is `main` not invoked automatically?** The top-level statements are already the program
> body. If `main` were also invoked implicitly, a script that explicitly writes `main()` would
> execute twice. The two rules cannot coexist, so Script mode has only one execution entry point:
> “top-level statements.”

The top level must likewise **not use `return`**: the Script top level is the module initialization
layer and has no function boundary to exit (RFC-010a rule ②), so it reports `E1109` at compile
time—rather than silently terminating initialization at runtime and skipping the remaining top-level
statements. To end a section of top-level logic early, place it in a function and control it at the
call site.

#### Bin: `main` Is the Entry Point

When a manifest exists, the file is an “executable target.” In this case:

- It must define a **binding** named `main`, whose value may be either a value or a function (#388's
  decision: the entry point is determined by the binding's existence—functions are already values,
  and the difference is only in evaluation strategy): a function `main` is called with zero
  arguments during entry; a value `main` is evaluated during initialization.
- Executable statements are not permitted at the top level—the program body is `main`.

```yaoxiang
main: () -> Void = {
    print("hello")
}
```

A value `main` is equally valid—it is evaluated during initialization, within the initialization
sequence (using the global binding topological order, with independent bindings following source
order):

```yaoxiang
main = {
    print("hello")
}
```

A missing `main` is a compile error (without `main`, all functions are unreachable). A non-callable
value `main` (such as `main: Int = 5`) is valid but has no observable effect—analogous to Rust's
empty `fn main() {}`.

> **Library files**: Files imported by other files with `use`, or files referenced by `[lib].path` /
> `[exports]`, do not require `main`—they are not program entry points.

#### Initialization of Top-Level Bindings

The initialization values of top-level bindings are evaluated **at runtime** and need not be
compile-time constants:

```yaoxiang
answer: Int = { 42 }              // Block value
inc: (Int) -> Int = (x) => x + 1
computed: Int = inc(41)           // Function call
```

Initialization executes in **dependency order**, regardless of written order (dependencies are
initialized first; independent bindings follow declaration order):

```yaoxiang
derived: Int = base * 3           // References base, which is declared later
base: Int = 7                     // Initialized first (topological sorting)
```

Moreover, **all binding initialization precedes all top-level statement execution**—side effects in
binding initializers occur before any top-level statement, regardless of how the two are interleaved
in the source:

```yaoxiang
print("a")                        // Executes later
x = { print("b") }                // Executes first (binding initialization runs as a whole first)
print("c")                        // Output order: b, a, c
```

A cyclic dependency is a compile error (the names in the cycle are listed):

```yaoxiang
a: Int = b + 1
b: Int = a + 1                    // Error: a → b → a
```

> **Design basis**: RFC-029f (file role model) and RFC-010a Appendix D (block binding decisions).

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
wholesale under RFC-029g and reverted to an ordinary identifier. See §1.4.1 for the literal reserved
words `true` / `false` / `void`, and §1.4.3 for the meta type name `Type` and the built-in type
names `Void` / `Never` / `Int` / `Float` / `Bool` / `Char` / `String`.

### A.1 Control Flow

```
if Expr Block (else if Expr Block)* (else Block)?
match Expr { MatchArm+ }
while Expr Block
for 'mut'? Identifier 'in' Expr Block
break | continue          // Only inside a loop (§3.4 / §3.5)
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

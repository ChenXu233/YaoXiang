# Frontend: Lexing and Syntax

> This article describes the current structure and boundaries of L2: how lexing produces tokens, how
> the Pratt parser is organized, and how errors are recovered. For type semantics, see
> [03](03-type-unification.md); for stage contracts, see [02](02-stage-contract.md).

## Lexing

`src/frontend/core/lexer/`:

| File           | Responsibility                                                                                                 |
| -------------- | -------------------------------------------------------------------------------------------------------------- |
| `tokenizer.rs` | Scanning loop: whitespace, comments, symbols, identifiers, numbers, strings, and the entry point for f-strings |
| `tokens.rs`    | `TokenKind` (the sole source of token kinds) and token structures                                              |
| `symbols.rs`   | Keyword and symbol tables                                                                                      |
| `literals.rs`  | Numbers (all bases/separators/suffixes), characters, strings, escapes, and f-string literals                   |
| `state.rs`     | Lexical state (position, interpolation stack, error collection)                                                |

Rules:

- Every token carries an absolute span in its source file (start/end line and column/offset); later
  stages must not recalculate or guess positions.
- Number scanning has a single path: it parses by radix and uniformly handles separators, prefixes,
  exponents, and overflow; scanning logic must not be duplicated at call sites.
- There is only one escape-decoding implementation, shared by strings, characters, and f-strings.
- During lexing, an f-string is split into text segments and interpolation expressions; the span of
  an interpolation records its absolute offset in the source file. Expressions inside interpolations
  are handed to the parser; the lexer does not perform a nested full tokenization.
- Invalid literals must produce a diagnostic and a token that allows parsing to continue (error
  recovery); they must never cause a panic or be silently swallowed.
- Lexical error codes and help text are defined in `src/util/diagnostic/codes/` and `locales/`;
  whenever the wording changes, all locales must be updated.

## Syntax

`src/frontend/core/parser/`:

| File                  | Responsibility                                                                                  |
| --------------------- | ----------------------------------------------------------------------------------------------- |
| `mod.rs`              | Entry points: `parse_module` / expression parsing / interface with callers                      |
| `parser_state.rs`     | Token cursor, scoped declaration accumulation, `TypeEnvProbe` injection                         |
| `pratt/precedence.rs` | The **sole** precedence and operator-properties table                                           |
| `pratt/nud.rs`        | Prefix/atomic parsing (literals, identifiers, grouping, blocks, if, match, lambda…)             |
| `pratt/led.rs`        | Infix/postfix parsing (binary operators, assignment, calls, fields, indexing, `?`, `as`, `in`…) |
| `statements/`         | Statements and declarations: bindings, functions, types, imports, patterns, type syntax         |
| `probe.rs`            | The `TypeEnvProbe` trait and `NameKind`; the parser queries the type layer only through it      |

Rules:

- Pratt parsing has a single binding-power ladder, all of which is defined in `precedence.rs`.
  Adding an operator requires changes only to this table, the token, `ast::BinOp`, SPEC, and the
  tests.
- Associativity is explicitly declared in the table; it does not rely on implicit conventions such
  as `bp_right = bp_left + 1`.
- The `parser` does not own type semantics: it does not identify built-in type names or predicate
  names and does not perform type checking; when such facts are needed, it queries them through
  `state.probe()`.
- When `Type::Name` is constructed, the probe determines its `NameKind`; subsequent matches no
  longer compare strings.
- Currying semantics of parentheses: `(T)` is a complete type (`Paren`), while `(a: T) -> R` is a
  parameter group; `NamedParen` only carries a named binder in the return position.
- Parameter names in function signatures belong to `Type::Fn.params` (`Param` includes the name); no
  parallel array of names is introduced.

## Error Recovery

- Syntax errors produce `Expr::Error` / `StmtKind::Error` placeholder nodes and skip ahead to a
  synchronization point (`synchronize()`: statement boundaries, declaration starts, block closures).
- Parsing continues after recovery so that a single compilation reports as many independent errors
  as possible; a single syntax error must not cause the entire tree to be discarded.
- An error node's span points to the offending token; later stages only suppress diagnostics when
  encountering an Error node and do not report the same error again.
- Multi-file forms are isolated by unit: a parse failure in one file does not affect diagnostic
  collection for other units.

## Tests

- Lexing: `lexer/tests/literals.rs` (various bases, escapes, f-strings, invalid forms).
- Syntax: `parser/tests/` (expressions, statements, declarations, types, patterns, error recovery).
- Precedence: `parser/tests/associativity.rs` locks down the associativity and hierarchy of each
  operator; every new operator must add a test.
- Corpus: `tests/yaoxiang/` and `tests/yaoxiang-multifile/` cover end-to-end syntax forms.

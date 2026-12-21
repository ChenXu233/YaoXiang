# Frontend and Types

> This article describes the lexical, syntactic, and type-representation boundaries of L2: how
> tokens are produced, how the Pratt parser is organized, and how types are converted between the
> AST and `MonoType`. For layering and routing, see [01-architecture.md](01-architecture.md); for
> the IR and acceptance criteria, see [03-ir-and-criteria.md](03-ir-and-criteria.md).

## Lexing

`src/frontend/core/lexer/`:

| File           | Responsibility                                                                                              |
| -------------- | ----------------------------------------------------------------------------------------------------------- |
| `tokenizer.rs` | Scanning loop: entry points for whitespace, comments, symbols, identifiers, numbers, strings, and f-strings |
| `tokens.rs`    | `TokenKind` (the sole source of token kinds) and the token structure                                        |
| `symbols.rs`   | Keyword and symbol tables                                                                                   |
| `literals.rs`  | Numbers (bases/separators/suffixes), characters, strings, escapes, and f-string literals                    |
| `state.rs`     | Lexical state (position, interpolation stack, error collection)                                             |

Rules:

- Every token carries an absolute span in the source file (start/end line and column/offset);
  subsequent stages must not recalculate or guess positions.
- Number scanning has a single path: parse by radix, uniformly handling separators, prefixes,
  exponents, and overflow; do not duplicate scanning logic at call sites.
- Escape decoding has only one implementation, shared by strings, characters, and f-strings.
- f-strings split text segments and interpolated expressions during lexing; interpolation spans
  record absolute source-file offsets. Expressions inside interpolations are passed to the parser
  for parsing; the lexical layer does not nest another complete tokenization pass.
- Invalid literals must report a diagnostic and produce a token that allows parsing to continue
  (error recovery); they must not panic or be silently swallowed.
- Lexical error codes and help text are defined in `src/util/diagnostic/codes/` and `locales/`; when
  changing the wording, update all locales simultaneously.

## Syntax

`src/frontend/core/parser/`:

| File                  | Responsibility                                                                                  |
| --------------------- | ----------------------------------------------------------------------------------------------- |
| `mod.rs`              | Entry point: `parse_module` / expression entry points / caller interface                        |
| `parser_state.rs`     | Token cursor, accumulation of declarations within scope, `TypeEnvProbe` injection               |
| `pratt/precedence.rs` | **Sole** precedence and operator-property table                                                 |
| `pratt/nud.rs`        | Prefix/atomic parsing (literals, identifiers, groups, blocks, if, match, lambda…)               |
| `pratt/led.rs`        | Infix/postfix parsing (binary, assignment, calls, fields, indexing, `?`, `as`, `in`…)           |
| `statements/`         | Statements and declarations: bindings, functions, types, imports, patterns, type syntax         |
| `probe.rs`            | `TypeEnvProbe` trait and `NameKind`; the parser asks the type layer only through this interface |

Rules:

- Pratt parsing has a single binding-power ladder, all of which is defined in `precedence.rs`.
  Adding an operator changes only this table + the token + `ast::BinOp` + SPEC + tests.
- Associativity is explicitly declared in the table; it must not rely on implicit conventions such
  as `bp_right = bp_left + 1`.
- The `parser` holds no type semantics: it does not classify builtin type names, classify predicate
  names, or perform type checking; when these facts are needed, it uses `state.probe()`.
- When constructing `Type::Name`, the probe determines `NameKind`; subsequent matches no longer
  compare strings.
- Parentheses have currying semantics: `(T)` is a complete type (`Paren`), while `(a: T) -> R` is a
  parameter group; `NamedParen` carries only a named binder in return position.
- Parameter names in function signatures belong to `Type::Fn.params` (`Param` carries its own name);
  no parallel array of names is introduced.

## Error Recovery

- Syntax errors produce `Expr::Error` / `StmtKind::Error` placeholder nodes and skip to a
  synchronization point (`synchronize()`: statement boundary, declaration start, block closure).
- Parsing continues after recovery so that a single compilation reports as many independent errors
  as possible; the entire tree must not be discarded because of one syntax error.
- The span of an error node points to the offending token; subsequent stages only suppress errors
  when encountering Error nodes and do not report the same error again.
- Multi-file configurations are isolated per unit: a failure to parse one file does not affect
  diagnostic collection for other units.

## Two Representations

| Representation | Location                          | Role                                                                                                                                                   |
| -------------- | --------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `ast::Type`    | `src/ast/mod.rs`                  | A type expression in the syntactic layer; constructed by the parser and used only in the compile-time semantics of L2/L3                               |
| `MonoType`     | `src/frontend/core/types/mono.rs` | The working representation of L3 and the type annotations used by the IR; carries resolved type parameters, type variables, and refinement information |

`ast::Type` currently has 13 variants: `Name` / `Struct` / `NamedStruct` / `Tuple` / `Fn` /
`Generic` / `Literal` / `Ptr` / `Ref` / `MetaType` / `ConstExpr` / `Paren` / `NamedParen`. Among
these, `Literal` / `ConstExpr` / `MetaType` and the parenthesized nodes are **compile-time-only**
forms; they must not enter the IR.

`MonoType` covers `Never` / `Void` / `Bool` / `Int` / `Float` / `Char` / `Struct` / `Enum` / `Fn` /
`TypeVar` / `TypeRef` / `Generic` / `Union` / `Intersection` / `Ref` / `AssocType` / `MetaType` /
`Literal` / `Refined` / dependent function types, and so on; `TypeVar` and its substituted form
exist only during type checking and must not enter the IR.

## Conversion Boundary

- The only producer-side conversion is `impl From<ast::Type> for MonoType` (`types/mono.rs`). Type
  checking, monomorphization, and IR construction all consume `MonoType`.
- The producer side has **no** reverse conversion from `MonoType` to `ast::Type`; monomorphization
  only writes back structured results and does not reconstruct syntactic types.
- IR type annotations may use only the resolved subset of `MonoType`: compile-time forms such as
  `TypeVar`, `MetaType`, `Literal`, and `ConstExpr` must not appear in instruction operands,
  function signatures, or `type_table`.
- Type equality = identity + type arguments; field tables are computed on demand by `apply_params`
  from the shared `StructBody` and are not inlined into type values.

## Type Identity

The identity of a nominal type is its **canonical path**, not its bare name. There is only one
encoding: `Nominal` in the type layer (which wraps `TypePath`), and `DefPath` plus the current
compilation handle `DefId` in the binding layer; `DefPath::project` is the sole qualified-name
projection, and projection is one-way (the identity string must not be split on dots or truncated
for reverse lookup).

Carriers (`types/mono.rs` and `types/identity.rs`):

- `StructType.identity`, `EnumType.name`, `MonoType::Generic.name`, and `MonoType::TypeRef` carry
  `Nominal`;
- `StructBody.interfaces` stores interface identities;
- a flat path with `module=""` represents a builtin, type parameter, or synthetic name;
- every type declared through `TypeDefinition` must carry a module, with no exception for std;
  never-declared names (phantom names) do not constitute an identity.

Method identity follows the same source of truth: the method-table key is `DefPath`, typecheck
resolves it through the single point `sema::import_face`, and the IR only reads the resolved
projection. For user-visible semantics, see
[Language Specification §2.3](../../reference/language-spec/type-system.md).

## Built-in Type Names

There are 15 built-in type names: `Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` /
`Int32` / `Int64` / `Float` / `Float32` / `Float64` / `Char` / `String` / `Bytes`.

- Each has only one spelling; `Int` / `Int64` / `String` and similar names have no lowercase or
  alias spellings.
- `()` is the type spelling of `Void`, carried by `Type::Name{"()"}`, and is not an independent
  variant.
- The authoritative resolution table is `MonoType::from_builtin_name` (`types/mono.rs`); the T2 gate
  of `type-tables --report` cross-checks it against `CONST_PARAM_TYPES` and the LSP type-name list.

## Name Classification and Probing

The parser holds no type semantics:

- `parser/probe.rs` defines the `TypeEnvProbe` trait and `NameKind`; when constructing `Type::Name`,
  the parser uses `state.probe()` to classify the name, fixing its classification in one step.
- The production entry point injects `BuiltinProbe`; unit tests use `NullProbe`.
- `CONST_PARAM_TYPES` belongs to L3 (`sema/probe.rs`); the parser must not hardcode builtin type
  names or predicate names (`check-boundary.py` B6).

## Operator Representations

- `ast::BinOp` / `ast::UnOp` are the primary representations in the syntactic layer.
- `const_data::BinOp` / `UnOp` are the representations used for compile-time constant evaluation;
  the two sides are semantically aligned, with the sole mapping point at
  `const_eval::convert_ast_binop`.
- Do not rename or duplicate a third enum merely to maintain alignment; adding an operator changes
  only the precedence table, `ast`, and the mapping point.

## Type-Table Enforcement Gates

`tools/type-tables` runs at build time (`build.rs` invokes `type_tables::build_gate`):

| Check                               | Content                                                                                                                                                                | Failure condition                                                                                                                                                               |
| ----------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| T1 Construction-site categorization | Scan `ast::Type` variants, count three categories of construction sites—parser-forward / AST→AST reconstruction / reverse bridge—and compare them against the baseline | An unregistered zero-forward-construction variant; a construction site appears for a registered variant; an exemption point is not hit; the baseline or counting criteria drift |
| T2 Name-table consistency           | `from_builtin_name`, `CONST_PARAM_TYPES`, and the LSP builtin-name list                                                                                                | The same name differs across the three tables; a removed spelling is added back                                                                                                 |
| T4 Variant→arm consistency          | The list of `Type` variants vs. the match arms of `From<ast::Type> for MonoType`                                                                                       | A variant has no arm, or an arm points to a removed variant (mostly guaranteed at compile time)                                                                                 |

T1/T2 are hard build failures; `REGISTERED_ZERO_FORWARD` and `DEAD_VARIANTS_03` are currently both
empty tables.

## Tests

- Lexing: `lexer/tests/literals.rs` (number bases, escapes, f-strings, invalid forms).
- Syntax: `parser/tests/` (expressions, statements, declarations, types, patterns, error recovery).
- Precedence: `parser/tests/associativity.rs` pins the associativity and precedence of each
  operator; every new operator must add a test case.
- Corpus: `tests/yaoxiang/` and `tests/yaoxiang-multifile/` cover end-to-end syntactic forms.

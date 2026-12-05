# Type Representations and Type Tables

> This document describes the **current** division of representation for types in L2/L3, conversion
> boundaries, identity rules, and generation-time gates. See [02](02-stage-contract.md) for stage
> contracts and [04](04-ssa.md) for type-annotation discipline in SSA IR.

## Two Representations

| Representation | Location                          | Role                                                                                                                              |
| -------------- | --------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| `ast::Type`    | `src/ast/mod.rs`                  | Syntax-layer type expressions; constructed by the parser and used only in the compile-time semantics of L2/L3                     |
| `MonoType`     | `src/frontend/core/types/mono.rs` | L3's working representation and IR type annotations; carries resolved type parameters, type variables, and refinement information |

`ast::Type` currently has 13 variants: `Name` / `Struct` / `NamedStruct` / `Tuple` / `Fn` /
`Generic` / `Literal` / `Ptr` / `Ref` / `MetaType` / `ConstExpr` / `Paren` / `NamedParen`. Among
these, `Literal` / `ConstExpr` / `MetaType` and parenthesized nodes are **compile-time only**; they
must not enter the IR.

`MonoType` covers `Never` / `Void` / `Bool` / `Int` / `Float` / `Char` / `Struct` / `Enum` / `Fn` /
`TypeVar` / `TypeRef` / `Generic` / `Union` / `Intersection` / `Ref` / `AssocType` / `MetaType` /
`Literal` / `Refined`, dependent function types, and more; `TypeVar` and substituted state exist
only during type checking and must not enter the IR.

## Conversion Boundaries

- The only conversion on the production side is `impl From<ast::Type> for MonoType`
  (`types/mono.rs`). Type checking, monomorphization, and IR construction all consume `MonoType`.
- There is **no** reverse `MonoType → ast::Type` conversion on the production side; monomorphization
  writes back structured results only and does not reconstruct syntax-level types.
- IR type annotations may use only the **resolved subset** of `MonoType`: compile-time forms such as
  `TypeVar`, `MetaType`, `Literal`, and `ConstExpr` must not appear in instruction operands,
  function signatures, or `type_table`.
- Type equality = identity + type arguments; the field table is computed on demand by `apply_params`
  from the shared `StructBody` and is not inlined into the type value.

## Type Identity

The identity of a nominal type is its **canonical path**, not its bare name. Identity has only one
encoding: at the type layer, `Nominal` wrapping `TypePath`; at the binding layer, `DefPath` plus the
`DefId` for the current compilation. `DefPath::project` is the only qualified-name projection, and
projections are one-way (identities must not be recovered by splitting on dots or truncating the
identity string).

Carriers (`types/mono.rs` and `types/identity.rs`):

- `StructType.identity`, `EnumType.name`, `MonoType::Generic.name`, and `MonoType::TypeRef` carry
  `Nominal`;
- `StructBody.interfaces` stores interface identities;
- flat paths with `module=""` represent built-ins, type parameters, or synthesized names;
- every type declared through `TypeDefinition` must carry a module, with no exception for std; names
  that were never declared (phantom names) do not constitute identities.

Method identity follows the same model: the method table is keyed by `DefPath`, typecheck resolves
it at a single point through `sema::import_face`, and the IR reads only the resolved projection. For
user-visible semantics, see
[Language Specification §2.3](../../reference/language-spec/type-system.md).

## Built-in Type Names

There are 15 built-in type names: `Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` /
`Int32` / `Int64` / `Float` / `Float32` / `Float64` / `Char` / `String` / `Bytes`.

- Each has only one spelling; names such as `Int` / `Int64` / `String` have no lowercase or alias
  spellings.
- `()` is the type notation for `Void`, represented by `Type::Name{"()"}`, and is not a separate
  variant.
- The authoritative resolution table is `MonoType::from_builtin_name` (`types/mono.rs`). The T2 gate
  in `type-tables --report` cross-checks it against `CONST_PARAM_TYPES` and the LSP type-name list,
  reconciling all three.

## Name Classification and Probing

The parser does not own type semantics:

- `parser/probe.rs` defines the `TypeEnvProbe` trait and `NameKind`; when constructing `Type::Name`,
  the parser classifies the name through `state.probe()`, fixing that classification once.
- The production entry point injects `BuiltinProbe`; unit tests use `NullProbe`.
- `CONST_PARAM_TYPES` belongs to L3 (`sema/probe.rs`); the parser must not hard-code built-in type
  names or predicate names (`check-boundary.py` B6).

## Operator Representations

- `ast::BinOp` / `ast::UnOp` are the primary syntax-layer representations.
- `const_data::BinOp` / `UnOp` are the representations used for compile-time constant evaluation;
  the two sides are semantically aligned, with the sole mapping point at
  `const_eval::convert_ast_binop`.
- Do not rename operators or copy them into a third enum merely to achieve alignment; adding an
  operator changes only the precedence table, `ast`, and the mapping point.

## Type Table Gates

`tools/type-tables` runs at build time (`build.rs` invokes `type_tables::build_gate`):

| Check                               | Content                                                                                                                                                                     | Failure Condition                                                                                                                                                              |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| T1 Construction-site classification | Scans `ast::Type` variants, counts construction sites in three categories—parser-forward / AST→AST reconstruction / reverse bridge—and reconciles them against the baseline | A zero-forward-construction variant is not registered; a registered variant has a construction site; an exemption site does not match; the baseline or counting criteria drift |
| T2 Name-table consistency           | `from_builtin_name`, `CONST_PARAM_TYPES`, and the LSP built-in name list                                                                                                    | The same name is inconsistent across the three tables; a removed spelling is added back                                                                                        |
| T4 Variant-to-arm consistency       | The `Type` variant list vs. the match arms of `From<ast::Type> for MonoType`                                                                                                | A variant has no arm, or an arm points to a removed variant (compile-time checks already guarantee most cases)                                                                 |

T1/T2 are hard build failures; `REGISTERED_ZERO_FORWARD` and `DEAD_VARIANTS_03` are currently both
empty tables.

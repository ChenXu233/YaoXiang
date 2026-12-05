# Unified Type Representation

> **Companion design document**. This document accompanies
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, tiering of acceptance criteria, and execution phase order are defined in the main RFC-039
> text; the positioning of each companion document is described in the
> [index for this directory](index.md).

## Scope and Positioning

### Coverage

Consolidate the multiple type representations currently running in parallel into one, and eliminate
the four categories of burden derived from them:

- **13 `ast::Type` variants with zero parser-forward construction** (`ast.rs:427-541` among the 26
  variants; see 2.2; “forward” excludes the reverse bridge and AST→AST reconstruction sites)
- **A hand-written synonym table for type names** (`mono.rs:839-886`; see 2.3; already consolidated
  into a 15-name resolution table)
- **The parser's genuine reverse dependencies on the typecheck layer** (2 sites; see 2.4)
- **An expression variant with zero production construction**, `Expr::FnDef` (**removed:
  2026-10-30**—the variant definition and every consumer arm were deleted; see 2.6)

The concrete deliverables are four items: a disposition table covering each of the 26 variants
individually (5.2), the semantic classification `NameKind` and elimination of synonym tables for
`Type::Name` (5.3), an injected `TypeEnvProbe` data flow (5.4), and type-table generation gates
T1/T2 (5.7; the original T3 was removed following the 2026-10-30 user decision).

### Directory Renaming and the Paths in This Document

RFC-039's directory layering mandates the execution-directory renames (`typecheck/`→`sema/`,
`middle/core/`→`middle/ir/`), to be **completed together with P5/P6, without phasing**. This
document's 50-item change list and all acceptance greps are written against the **pre-rename current
paths**—they constitute the implementation baseline for the P6 batches **before the rename batch**;
the directory rename at the end of each batch is a **pure move batch** (C1 zero-diff) in a separate
commit. The baseline becoming invalid after the rename commit is expected; use git history as the
bisection basis.

### Not Covered

- **How to perform the directory rename**. `Type` does not move out of `parser/ast.rs` in this
  phase; only a new `lower.rs` is added under `types/` as the single conversion point. The directory
  rename (`typecheck/`→`sema/`, etc.) is performed at the end of P5/P6 according to the directory
  layering; its target form is shown in the target directory structure in `01-routing.md`.
- **The four-layer model and dependency-direction rules**. See [01-routing.md](01-routing.md).
- **Tiering of equivalence criteria and validator implementation**. The definitions of C1-C6 and the
  three tiers of criteria (IR validator / canonicalized snapshots / corpus differential) are in
  [07-equivalence-oracle.md](07-equivalence-oracle.md). This document cites only **C3
  (type-representation convergence)** as its acceptance criterion.
- **SSA conversion**. See [04-ssa.md](04-ssa.md). This document is its prerequisite, for the reasons
  described below.
- **The global P1-P10 execution sequence**. See the main RFC-039 text and
  [02-stage-contract.md](02-stage-contract.md). This document gives only the phase breakdown for its
  own track (see “Implementation Notes”).

### Division of Labor with RFC-039

RFC-039 is the higher-level general plan: the four-layer model, criterion tiering, cross-document
phase ordering, and “why perform this refactoring now.” This document is the construction blueprint
for **the single type-representation convergence track** in RFC-039: precisely which variants to
delete, which files to change, in what order, and which gates prevent regression.

All line numbers, variant lists, and construction-site counts in this document come from static
verification of `src/`, with each item providing `file:line` evidence. **This document does not
record the execution process; it records code facts and the dispositions derived from them.**

For ease of cross-referencing with documents in the same batch, the “Target Design” and “Detailed
Design” chapters retain the `5.x` / `6.x` subsection numbering used here; the remaining chapters
follow this directory's common style.

### Why This Must Precede SSA Conversion

`ir::Type` is not a third independent type; it is a `pub use` alias of `ast::Type` (the `pub use`
line at the head of `src/middle/core/ir.rs` before 6.2.2; the alias has since been removed, so it is
no longer referenced by line number below). [04-ssa.md](04-ssa.md) is to introduce register type
annotations and new instructions into the IR. If the representations are not consolidated first, SSA
type annotations will follow the `ir::Type` alias and grow directly on the syntactic type's 26
variants, thereby institutionalizing a third representation.

The current capability boundary of `ir::Type` is fixed by two variants:

- `ast::Type::ConstExpr(Box<Expr>)` (`ast.rs:505`) embeds a complete expression tree in a type. It
  is impossible for an `Expr` to appear in an IR instruction's type annotation.
- `ast::Type::Literal { name, base_type }` (`ast.rs:475-481`) carries the source name and `Span`; it
  is the syntactic form of a compile-time literal type, not a runtime type.

Applying SSA type annotations over 26 variants would permanently cement the 13 dead variants and the
two syntax-only variants into the IR contract.

## Current State

Everything below is a statement of code fact, not a proposal. Each item provides `file:line`
evidence.

### 2.1 Three Parallel Representations and the Lossy Bridge

> **Status note (2026-10-28, implemented)**: this section records the state **before** 6.2 was
> implemented. (6.2.1 / 6.2.2 / 6.2.3) changed four type carriers to carry `MonoType`, deleted the
> lossy bridge `From<MonoType> for IrType`, and removed the `ir::Type` re-export alias. Every
> statement below involving `ir::Type` or the lossy bridge is therefore a **pre-change** fact;
> locations marked “deleted in 6.2.2” describe measures now in effect. Implementation details and
> measured figures are in the commit message for task 6.2.

The multiplicity of type representations is the common upstream cause of four independent defects:

| Downstream symptom                                                                | Causal relationship to type representation                                                                                                                                                                                                                                                                                                              |
| --------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The same type text has multiple valid AST forms                                   | Because `Type::Int(64)` (`src/frontend/core/parser/ast.rs:432`) and `Type::Name { name: "Int" }` (`ast.rs:428-431`) are **semantically equivalent but different types**, the parser chooses the latter, and typecheck must add a table to translate the former back                                                                                     |
| Bytecode-layer signatures differ from IR-layer signatures                         | Because `ir::Type` is an alias rather than an independent type, `BytecodeFunction` (`src/middle/core/bytecode.rs:808`) can only obtain the alias. Thus `params` is declared as `Vec<ir::Type>` (`bytecode.rs:812`), while `FunctionCode` (`src/middle/passes/codegen/bytecode.rs:275`) declares `params` as `Vec<MonoType>` (`codegen/bytecode.rs:277`) |
| Adding one built-in type name requires changes in multiple places, with no checks | Because the name→type mapping is scattered across `from_builtin_name` (`src/frontend/core/types/mono.rs:839-886`) and the string match in `bytecode.rs:2371-2376`; both copies are written out separately and never cross-checked                                                                                                                       |
| The parser hard-codes `"Terminates"`                                              | Because the parser cannot determine “is this a type?” or “is this an operator interface?”, it must embed type-layer knowledge in the syntax layer as a string literal (`src/frontend/core/parser/statements/declarations.rs:496`)                                                                                                                       |

**The first three are representation problems; the fourth is a downstream side effect of a
representation problem.** Doing only item 1 (deleting dead variants) leaves the synonym table and
reverse dependency in place; doing only item 4 (injecting a callback into the parser) builds on
representations that remain inconsistent.

One of the three parallel representations is an alias illusion:

| Name        | Definition location                                                        | Size        | Role                                                    |
| ----------- | -------------------------------------------------------------------------- | ----------- | ------------------------------------------------------- |
| `ast::Type` | `src/frontend/core/parser/ast.rs:427-541`                                  | 26 variants | Syntax-layer type                                       |
| `MonoType`  | `src/frontend/core/types/mono.rs`                                          | 1077 lines  | Semantic-layer type (after monomorphization)            |
| `ir::Type`  | Before 6.2.2: head of `src/middle/core/ir.rs` (that line has been removed) | —           | **`pub use crate::frontend::core::parser::ast::Type;`** |

Before 6.2.2, the head of `ir.rs` first had a `pub use … parser::ast::Type;` line, immediately
followed by a `use … typecheck::MonoType;` line. The IR module depended on two “type” symbols at
once, even though one was merely an alias. (Both lines disappeared with the removal of that alias,
so they are no longer referenced by line number.)

The serialization side has a fourth type carrier:

| Carrier                         | Element type    | Location                                   |
| ------------------------------- | --------------- | ------------------------------------------ |
| `BytecodeModule.type_table`     | `Vec<ir::Type>` | `src/middle/core/bytecode.rs:854`          |
| `FunctionCode.type_table`       | `Vec<MonoType>` | `src/middle/passes/codegen/bytecode.rs:32` |
| Interpreter module `type_table` | `Vec<ir::Type>` | `src/backends/interpreter/image.rs:44`     |

**Lossy bridging (pre-change fact; this impl was deleted in 6.2.2).** `From<MonoType> for IrType`
(formerly at `src/middle/core/bytecode.rs:2353-2390`) degraded `MonoType` to `ast::Type`, and its
**information loss was silent**:

```rust
// bytecode.rs:2371-2376
MonoType::Generic { name, args } => match name.as_str() {
    "String" => IrType::String,
    "Bytes" => IrType::Bytes,
    "Tuple" => IrType::Tuple(...),
    _ => IrType::Void,          // ← any other generic type silently becomes Void
},
// bytecode.rs:2378-2385
MonoType::Struct(_) | MonoType::Enum(_) | MonoType::Ref { .. }
    | MonoType::TypeVar(_) | MonoType::TypeRef(_) | MonoType::Union(_)
    | MonoType::Intersection(_) | MonoType::AssocType { .. } => IrType::Void,
```

All 8 `MonoType` variants collapsed into `IrType::Void`, in addition to an `_ => IrType::Void`
fallback (`bytecode.rs:2386-2387`; the comment itself acknowledges this as a “transition branch
before deleting enum variants”).

Here, `IrType::Void` is a **legal type value, not an error signal**. Downstream code therefore
cannot distinguish “this function really returns `Void`” from “this function's return type was lost
during bridging”—one reason why the “type consistency” invariant of the first validator layer in 07
cannot currently pass on this code.

At the same time, `IrType::String` / `IrType::Bytes` point to `ast::Type::String` (`ast.rs:435`) and
`ast::Type::Bytes` (`ast.rs:436`), which are precisely the dead variants to be removed in 2.2—**both
ends of the lossy bridge point to dead code**.

**Current state (from 6.2.2 onward)**: the impl has been **removed entirely**, and decoding no
longer degrades and reconstructs `MonoType` as `ast::Type`—all four carriers now carry `MonoType`:
`BytecodeFunction.params` (`src/middle/core/bytecode.rs:814`) and `return_type` (same file, `:816`),
`BytecodeModule.type_table` (same file, `:856`), and `Image.type_table`
(`src/backends/interpreter/image.rs:44`); decoding now copies values unchanged (`bytecode.rs:2315`,
`:2316`, `:2346`). The collapse described above **no longer occurs**: those 8 `MonoType` variants
retain their real types in signatures and type tables, and `IrType::Void` no longer doubles as a
substitute for “information loss.” The `ir::Type` re-export alias (the `pub use ... ast::Type` line
at the head of `src/middle/core/ir.rs` before 6.2.2) has also been reduced to a private import—the
IR layer no longer publicly re-exports a syntax-layer type. The IR layer previously had three
carriers that directly held `ast::Type` (`Instruction::Cast.target_type` /
`Instruction::TypeTest.ty` / `FunctionBody::TypeDecl.definition`): the first two were removed
together with the two **zero-producer** dead variants (their payloads were already discarded
downstream); the last was replaced with the IR-native narrowed carrier [`TypeDeclBody`] (field table
`Vec<TypeDeclField>` plus bytecode type-table entry `self_type: MonoType`)—**the IR layer no longer
holds any `ast::Type`, and `src/middle/core/ir.rs` no longer imports the syntax-layer `ast`**. The
same-named bytecode-side `BytecodeInstr::Cast` is a separate construct (its payload is a type-table
index `u16`, not a syntax type) and remains unchanged.

### 2.2 Parser-Forward Zero-Construction Variants

**Definition of the metric**: the construction-site scan covers all of `src/`, excluding `tests/`
and `*/tests/*`. A **construction site is a `Type::<variant>` path in expression position** (pattern
positions do not count), and sites must be **listed in three separate categories and must not be
combined**: ① **parser-forward** (parser → AST); ② **AST→AST reconstruction** (the two replacement
functions in `middle/passes/mono/function.rs`); ③ **reverse bridge** (`From<MonoType> for IrType`
and `mono_to_ast_type`).

Of the 26 variants of `ast::Type`, the following 13 have zero construction in the **parser-forward**
direction (reconstruction sites in the latter two categories are described in 2.2.1 / 2.2.2):

| Variant                              | Definition       | Parser-forward construction sites                                                                                                                                                                                                                                                                                 |
| ------------------------------------ | ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Int(usize)`                         | `ast.rs:432`     | None (`mono.rs:699` is a match arm)                                                                                                                                                                                                                                                                               |
| `Float(usize)`                       | `ast.rs:433`     | None (`mono.rs:700` is a match arm)                                                                                                                                                                                                                                                                               |
| `Char`                               | `ast.rs:434`     | None (`mono.rs:701` is a match arm)                                                                                                                                                                                                                                                                               |
| `String`                             | `ast.rs:435`     | None (`mono.rs:702` is a match arm)                                                                                                                                                                                                                                                                               |
| `Bytes`                              | `ast.rs:436`     | None (`mono.rs:703` is a match arm)                                                                                                                                                                                                                                                                               |
| `Bool`                               | `ast.rs:437`     | None (`mono.rs:707` is a match arm)                                                                                                                                                                                                                                                                               |
| `Void`                               | `ast.rs:438`     | `types.rs:836` (**the sole forward site = error fallback** `_ => (Vec::new(), Type::Void)`, registered as an itemized exemption; eliminated with 6.4 #12)                                                                                                                                                         |
| `Enum(Vec<String>)`                  | `ast.rs:449`     | None (`mono.rs:747` is a match arm)                                                                                                                                                                                                                                                                               |
| `Union(Vec<(String, Option<Type>)>)` | `ast.rs:448`     | None (`mono.rs:743` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                                    |
| `Option(Box<Type>)`                  | `ast.rs:455`     | None (`mono.rs:770` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                                    |
| `Result(Box<Type>, Box<Type>)`       | `ast.rs:456`     | None (`mono.rs:771` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                                    |
| `Sum(Vec<Type>)`                     | `ast.rs:472`     | None (`mono.rs:814` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                                    |
| `AssocType { .. }`                   | `ast.rs:463-471` | None (`mono.rs:781-786`, `formatter/handlers/types.rs:84`, and `semantic_tokens.rs:230` are match arms); **2 production AST→AST reconstruction sites**: `function.rs:456` (`substitute_type_ast`) and `function.rs:623` (`substitute_type_in_ast`), rewritten in the same batch as 6.3; **disposition unchanged** |

> **Definition-column line-anchor drift registration (P6 6.0 measurement, 2026-10-27)**: the
> “Definition” columns in this table and in the 5.2 table were written on 2026-10-05. Seventeen
> lines were later added before the `ast::Type` enum (`pub enum Type` moved from 427 to 444), so the
> definition lines of **all 26 variants shifted uniformly by +17** (for example, `Int` moved from
> 432 → 449, and `NamedParen` from 533-540 → 550-557). This round only **registers** the drift and
> does not modify the table body; subsequent references use the `ast::Type` symbol anchor as the
> authoritative reference.

The root-cause chain can be fully verified:

1. **The parser represents every primitive type as `Type::Name { name }`**—the fallback arm in
   `src/frontend/core/parser/statements/types.rs:162-165` directly returns
   `Some(Type::Name { name, span: name_span })`.
2. **`Result` / `Option` are not lowered into dedicated nodes**—the comment in `types.rs:392-396`
   explicitly states: “RFC-010: Result/Option are not lowered into dedicated AST nodes… they use the
   same `Type::Generic` path as user-defined generic types. The type representation remains
   `Generic{"Result"/"Option", args}`.”
3. **The sole forward construction site of `Type::Void` is an error
   fallback**—`_ => (Vec::new(), Type::Void)` at `types.rs:836`, at the end of a match returning
   `(Vec<Param>, Type)`.

`NamedStruct` (`ast.rs:443-447`), `Literal` (`ast.rs:476-482`), and `MetaType` (`ast.rs:497-504`)
have production construction sites: `types.rs:364`, `types.rs:571`, `types.rs:100`, and
`declarations.rs:573`. They are not dead variants.

**These 13 variants have construction sites in test code**
(`src/frontend/core/types/tests/mono.rs:27-40`, `97`, `119-145`, `221`;
`src/frontend/core/typecheck/inference/tests/statements.rs:81`, `366`, `525`, `567`, `591`, `620`).
The wording in this document is therefore “**parser-forward zero construction**”: it means neither
“zero references globally” nor “zero production construction”—11 of these items do have production
construction sites in the other two categories. These tests themselves codify the behavior under
test: they assert exactly what these syntactic forms lower to as `MonoType`, even though the parser
never produces them. When deleting variants, these tests must be deleted or rewritten as well.

#### 2.2.1 Metric Boundary (1): The Reverse Bridge Reconstructs Seven of Them

The “forward zero construction” designation in the table above holds only in the **parser → AST
forward-construction** direction. In the reverse direction, there are two production-grade
`MonoType → ast::Type` reconstructions that **actually construct seven variants from the table
above**:

| Reverse bridge                                                 | Location                                 | Reconstructed members of the 13-variant list                                                                             |
| -------------------------------------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `From<MonoType> for IrType`                                    | `bytecode.rs:2353-2390`                  | `Int` (`2357`), `Float` (`2358`), `Bool` (`2359`), `Char` (`2360`), `Void` (`2361`), `String` (`2372`), `Bytes` (`2373`) |
| `mono_to_ast_type` (nested fn inside `substitute_type_in_ast`) | `middle/passes/mono/function.rs:507-529` | `Int` (`512`), `Float` (`513`), `Bool` (`514`), `Char` (`515`), `Void` (`516`), `String` (`522`), `Bytes` (`523`)        |

```
// middle/passes/mono/function.rs:511-527
match mono {
    MonoType::Int(n) => AstType::Int(*n),
    MonoType::Float(n) => AstType::Float(*n),
    MonoType::Bool => AstType::Bool,
    MonoType::Char => AstType::Char,
    MonoType::Void => AstType::Void,
    MonoType::TypeRef(name) => AstType::Name { name: name.clone(), span },
    // #299: Container types such as String/Bytes are now Generic and are converted back to AstType via type_name
    MonoType::Generic { name, .. } if name == "String" => AstType::String,
    MonoType::Generic { name, .. } if name == "Bytes" => AstType::Bytes,
    _ => AstType::Name { name: mono.type_name(), span },
}
```

**This metric boundary directly affects disposition**:

- The `bytecode.rs` site disappears with #28 in 6.3 (deleting the entire `From<MonoType> for IrType`
  impl), so it adds no separate cost.
- `function.rs:507-529` **is not covered by any existing change item**. It is a `MonoType → AstType`
  type-name inverse resolver (marked `#299` in the comment), converting `String` / `Bytes` from
  `Generic` back into dedicated variants by name. After deleting `ast::Type::String` / `Bytes`,
  these two guard branches must be rewritten; after deleting `Int` / `Float` / `Bool` / `Char` /
  `Void`, the behavior of the `_` arm changes (some types that previously landed there will silently
  take the `AstType::Name` path instead). This is item 47 added to 6.3.
- **Direct consequence for the gate**: a T1 that scans only forward construction sites would
  classify those 7 variants as having construction sites and exclude them from the deletion list. T1
  must explicitly include the reverse bridge in its metric, or the gate's conclusion will contradict
  the disposition table in this document (see 5.7).

#### 2.2.2 Metric Boundary (2): AST→AST Reconstruction (the Third Category Added in This Revision)

`substitute_type_ast` (320-497) and `substitute_type_in_ast` (499-655) in
`middle/passes/mono/function.rs` are **AST→AST** type-variable substitutions (recreating an existing
AST type, **not** `MonoType → AST`). The P6 T1 gate measurement (6.0.2 baseline, 2026-10-27) found
**15 variants / 28 sites**, of which **5 variants / 10 sites** belong to the 13-variant list above:

| Variant     | AST→AST reconstruction sites |
| ----------- | ---------------------------- |
| `Union`     | `377`, `606`                 |
| `Option`    | `427`, `600`                 |
| `Result`    | `431`, `602`                 |
| `Sum`       | `467`, `632`                 |
| `AssocType` | `456`, `623`                 |

**When 6.3 deletes these 5 variants, it must rewrite these 10 sites in the same batch**; otherwise,
those arms will fail to compile after the variants are removed. **Implemented (2026-10-29)**: all 10
sites were deleted; see the disposition table in the task 6.3 commit message.

### 2.3 Hand-Written Synonym Table

`MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs`; measured at 841-867 / **13 arms**
when this section was written, versus **839-886 / 15 arms / 16 spellings**) uses a string table to
map type names to `MonoType`:

```
"Int" | "int" | "Int64" | "int64" | "i64"  => Some(MonoType::Int(64)),   // :843
"DateTime" | "datetime"                     => Some(MonoType::Int(64)),   // :850
"Int32" | "int32" | "i32"                   => Some(MonoType::Int(32)),   // :851
...
"Void" | "void" | "()"                      => Some(MonoType::Void),      // :863
```

**The sole reason this table exists is to bridge the AST layer's inconsistency**: because
`Type::Int(64)` and `Type::Name { name: "Int" }` are semantically equivalent but different types in
the AST layer (and the parser only produces the latter), `from_builtin_name` must accept case
variants, abbreviations, signed names, and the `DateTime` alias. The presence of `"()"` on the
`Void` line is especially telling—it works with the `Type::Void` fallback at `types.rs:836`.

The same knowledge—which names are built-in type names—exists in seven copies throughout the
repository, with no consistency checking between them:

| #   | Location (**measured 2026-10-27**; this section was written on 2026-10-05, and the original line numbers have drifted) | Form                                                                                                                                                                                                               |
| --- | ---------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | `MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs`, measured 839-886 / **15 arms / 16 spellings**)       | String match, name → `MonoType`                                                                                                                                                                                    |
| 2   | `src/middle/core/bytecode.rs:2371-2376`                                                                                | String match, duplicating `"String"` / `"Bytes"` / `"Tuple"`                                                                                                                                                       |
| 3   | `CONST_PARAM_TYPES` (`src/frontend/core/parser/ast.rs`, measured 855-858)                                              | `&[&str]` constant containing 15 const generic parameter names (`"Int"` / `"Bool"` / `"Float"` / `"I8"`…`"F64"` / `"Char"` / `"String"`)                                                                           |
| 4   | `src/lsp/world.rs:182`                                                                                                 | LSP-side list of built-in type names (14 entries = the 15 names minus `()`)                                                                                                                                        |
| 5   | `ConstKind::from_ast_type_name` (`src/frontend/core/types/const_data.rs`, measured 407)                                | String match, name → `ConstKind`. **Coverage differs from item 1**: it does not accept lowercase or the `i64` / `i32` family of aliases (registered by the P0 gate on 2026-10-06)                                  |
| 6   | `eval_builtin`'s base-type size table (`src/frontend/core/types/eval/const_eval.rs`, measured 497-512)                 | String match, name → byte size. Previously contained a `"Uint"` arm (item 1 has no `Uint` mapping)—that arm was removed, and `sizeof(Uint)` now reports Unknown type. **Dead arm, living evidence of table drift** |
| 7   | `to_type_id` (`src/middle/passes/codegen/bytecode.rs`, measured 735-775; `"Set" => 25` at 762)                         | String match, built-in name → serialized type ID. `"Set" => 25` contradicts the typecheck-side “Set except name” decision (`inference/expressions.rs:2917-2918`, #300 decision 4)                                  |

> **Line-anchor drift registration (P6 6.0 measurement, 2026-10-27)**: the line numbers of all seven
> copies in this section **have drifted** (item 1 by +223, and the others by 2-9 lines), but **the
> number of entries and their contents have not changed** (item 1 had 13 arms when this section was
> written, item 3 had 15 entries, and item 4 had 15 entries; item 1 now has 15 arms / 16 spellings,
> and item 4 has 14 entries). Subsequent references use the **symbol anchor + repository path** as
> the authoritative reference; the line numbers in this table are for locating entries only. The
> discrepancy between item 1's arm count and items 5 / 6 / 7—the `Uint` dead arm and the conflict
> between `Set` and the typecheck side—**still exists**; this section changed no code.

Item 3, `CONST_PARAM_TYPES`, is used by `extract_generic_param_names`
(`src/frontend/core/parser/ast.rs`, measured 932) to identify const generic parameters. It
enumerates names that “may serve as const parameter types,” which has a **partially overlapping but
non-identical relationship** with the full set in `from_builtin_name`, and no mechanism guarantees
that the two stay synchronized. Item 4 is a fourth copy used for LSP syntax highlighting and hover,
likewise without validation (T2's comparison scope includes it).

Items 5-7 were first registered by `check-concepts.py` on 2026-10-06: item 5 is a second type-name
synonym table; items 6 / 7 share the same root as items 1-4 (string-keyed tables mapping built-in
names to semantics / IDs), though their uses differ and they drift with the same risk. The same gate
run also found 11 string dispatches for built-in container names on the typecheck / eval / middle
side (`"List" | "Vec" | "Array"` ×4, `"String" | "Bytes"` ×4, etc.). **These are outside both this
section and the parser data-flow scope in 5.4**; the inventory and disposition are registered in
[06-cleanup-inventory.md](06-cleanup-inventory.md) §G3 as P6 expanded-verification items.

### 2.4 The Parser's Reverse Dependency on the Type Layer

RFC-039 route table C records 3 entries (`declarations.rs:27-80` calls `is_type_param_annotation` /
`name_used_as_type`, both of which belong to the type layer). **Measurement differs from that
description**: these two functions are defined inside the parser itself, not in the type layer.

- `is_type_param_annotation` is defined at
  `src/frontend/core/parser/statements/declarations.rs:27-33` (the repository's only `fn`
  definition)
- `name_used_as_type` is defined at `declarations.rs:42-80` (the repository's only `fn` definition)
- `declare_predicate` / `is_predicate_name` are defined at
  `src/frontend/core/parser/parser_state.rs:46` / `54`, also inside the parser

There are only **2 production-code cross-layer references** to `typecheck`, and both call the same
function, `crate::frontend::core::typecheck::operator_interfaces::spec`:

| #   | Location                                                  | Enclosing function                    | Purpose                                                                                               |
| --- | --------------------------------------------------------- | ------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| 1   | `src/frontend/core/parser/statements/declarations.rs:509` | Signature-parameter filtering closure | Determines constraint-position parameters (`T: Add`), which do not occupy runtime parameter positions |
| 2   | `src/frontend/core/parser/ast.rs:930`                     | `extract_generic_param_names`         | Determines constraint-position parameters and produces `GenericParamName` with `constraints`          |

The second site is deeper—the **`parser/ast.rs` file itself** (`ast.rs:847-948`, the entire block
alongside `StmtKind`/`Expr`) directly references a typecheck symbol. Route table C records only the
`declarations.rs` site.

Together with the hard-coding in `declarations.rs:498-499`, it forms one judgment:

```rust
// declarations.rs:498-499
// Expanded as built-in predicates are added (the future open-set approach: pass predicate names down to
// the parser, or change to a form determinable by the syntax layer).
// The parser does not hold a type environment, so it looks in two places: hard-coded built-in predicates,
// plus the declarations parsed so far (`declare_predicate`).
let is_predicate_app =
    |n: &str| n == "Terminates" || state.is_predicate_name(n);
```

The comment itself admits that this is the temporary form of a “future open-set approach.”
`n == "Terminates"` **embeds type-layer knowledge in the syntax layer as a string literal**.

**Why this is downstream of the type-representation problem**: the parser needs to ask “is this an
operator-interface name?” because it must distinguish whether `Type::Name` refers to a type or an
interface constraint. **`Type::Name { name: String }` uses an undifferentiated string to carry at
least 4 meanings** (concrete type / type variable / constraint name / predicate name). The syntax
layer cannot determine this by itself, so the decision is forced up into the type layer.

#### Duplicate Implementation: Same Name and Meaning, with Divergent Behavior

There are two implementations of `name_used_as_type`. The comment at `ast.rs:843-846` acknowledges
this:

```rust
/// Whether a parameter name is treated as a type reference in the given type (`(N: Int) -> (n: N)`'s `N`).
///
/// Semantically equivalent to `name_used_as_type` in `declarations.rs`; implemented independently here to avoid
/// a cross-module dependency within the parser.
pub fn name_used_as_type_in(   // ast.rs:847
```

The two implementations **have already diverged**:

| Dimension               | `name_used_as_type` in `declarations.rs:42-80`                                 | `name_used_as_type_in` in `ast.rs:847-885`           |
| ----------------------- | ------------------------------------------------------------------------------ | ---------------------------------------------------- |
| Signature               | Takes an `is_predicate: &dyn Fn(&str) -> bool` callback                        | No callback                                          |
| `Type::Generic` branch  | Short-circuits through `is_predicate(app_name)` and returns `false` (`:54-56`) | No such short-circuit; directly recurses into `args` |
| `Type::Struct { body }` | **Absent** (falls through to `_ => false`)                                     | **Present** (`:871-879`, traverses `Field` / `Expr`) |
| `Type::NamedStruct`     | **Absent**                                                                     | **Present** (`:880-882`, traverses `fields`)         |

The comment at `ast.rs:868-870` records the origin of the latter two branches: “Previously these two
branches were missing; when a const generic parameter was referenced in a definition body, it could
not be determined that it was ‘used as a type’, and annotation validation incorrectly reported a
valid const parameter as an unknown name.”

In other words, **the function was copied to avoid a cross-module dependency, but subsequent fixes
did not flow back to the original**. The `ast.rs` version recursively traverses fields in a
definition body, while the `declarations.rs` version does not—the same source fragment produces
different conclusions at two decision points. This duplicate must be merged when 5.3 introduces
`NameKind`.

### 2.5 Parallel Operator Enums

There are two operator enums. They do not reference each other, and **their members have already
diverged**:

| Concept         | Syntax layer                    | Constant-evaluation layer                                             | Difference                                                                                                                                  |
| --------------- | ------------------------------- | --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| Binary operator | `ast::BinOp` (`ast.rs:191-213`) | `const_data::BinOp` (`src/frontend/core/types/const_data.rs:234-258`) | The syntax layer alone has `Neq` (`:197`), `Range` (`:205`), and `Assign` (`:206`); the constant layer uses `Ne` (`:243`) rather than `Neq` |
| Unary operator  | `ast::UnOp` (`ast.rs:217-223`)  | `const_data::UnOp` (`const_data.rs:321-330`)                          | The syntax layer alone has `Deref` (`:222`); the constant layer alone has `BitNot` (`:329`)                                                 |

Each also independently implements a complete `Display` (`const_data.rs:291-317`) and classification
predicates (`const_data.rs:260-289`'s `is_arithmetic` / `is_comparison` / `is_logical` /
`is_bitwise`).

**Why this is part of the type-representation problem**: `ast::BinOp::Assign` (`ast.rs:206`) and
`ast::UnOp::Deref` (`ast.rs:222`) **are not types**. When they appear in type-position expressions,
they fall into `Type::ConstExpr` (`ast.rs:506`), meaning a “compile-time-only variant.” This is
directly related to the IR-layer type discipline in 6.1: after convergence, `Type::ConstExpr`
disappears following `Type → MonoType`, and IR can never see it, while `Assign` / `Deref` continue
to exist through paths such as `ir_gen.rs`'s `BinOp::Assign => Ok(MonoType::Void)`
(`inference/expressions.rs:875`). The divergence between the two enums makes it impossible to
determine from either side alone which operators may appear in type positions.

This phase does not merge the two enums (their ownership is described under “operator change
surface” in [05-frontend-paradigm.md](05-frontend-paradigm.md)), but the T1 gate's scan targets
should include `ast::BinOp` / `ast::UnOp`, making newly added zero-construction operators equally
visible.

### 2.6 `Expr::FnDef`: An Expression Variant with Zero Production Construction (Removed: 2026-10-30)

**This section records an implemented fact**: `Expr::FnDef` used to be a variant of `ast::Expr`. The
claim of **zero production construction** is correct—the repository had only two construction sites
(`src/frontend/core/parser/tests/ast.rs` and `src/frontend/core/typecheck/tests/checker.rs`), both
in tests.

However, there were **far more than 4 consumer sites**: the baseline had **15 production consumer
sites** (categorized in 5.5), plus 6 comments mentioning the variant; at the completed 6.4 state,
`git grep -n "FnDef" -- src/` measured **25 lines / 16 files** = 1 definition + 15 production
consumers + 3 test constructions + 6 comments.

**The path actually used for function definitions** is: `pratt/nud.rs` constructs `Expr::Lambda`,
and `parser/statements/declarations.rs` constructs `StmtKind::Assign` (placing the `Lambda` in
`value`). In other words, the `FnDef` branch was **a parallel path that never executed but was
maintained by 19 code locations** (15 consumers + 3 test constructions + 1 definition).

**Completed state**: the variant definition and every consumer arm were **removed completely**;
`git grep -n "Expr::FnDef" -- src/` within `src/` now returns 0 matches (only 2 explanatory comments
containing the bare word `FnDef` remain). See the task 6.5 commit message for the per-location
disposition table, test migration, and measured figures; see 5.5 for the design on how to merge the
paths.

### 2.7 Syntax Nodes Storing Semantics on Behalf of the Type Layer

**First, `StmtKind::Assign` used to carry typechecker-specific fields (fixed: 2026-10-30).** Before
6.5.2, the `Assign` variant contained `signature_params: Vec<Param>` (formerly `ast.rs:244-245`),
and its comment explicitly stated: “The first parameter group of the signature is preserved as-is
(including parameter names), for typechecker `classify_generic_params` use”—the statement AST
reserved a dedicated slot for the type checker.

The current representation co-locates parameter names and types in the type annotation
`Type::Fn.params` (`Vec<Param>`), whose sole access point is `Type::fn_params_flat` (`ast.rs:985`).
`Assign` no longer stores a separate parameter table; `TypeDefinition` instead carries the
declaration signature `type_annotation: Option<Type>` (the same carrier as `Assign`).

**Second, expression position is treated as a parameter list.** `(a: Int, b: Int)` is parsed at
`src/frontend/core/parser/pratt/nud.rs:505-514` as
**`Expr::Lambda { params, body: Box::new(Block { stmts: Vec::new(), .. }) }`**—a **Lambda with an
empty body**. It is then “retrieved” by the `Expr::Lambda { params, .. } => Some(params.clone())`
arm at `src/frontend/core/parser/pratt/led.rs:466` and treated as a parameter list.

In other words, a normal AST variant is used as a **temporary parameter-list carrier**, and another
module's match arm restores its meaning.

**Third, `Type::NamedParen` carries the return-position binder name.** The comment at
`ast.rs:518-532` explicitly states:

> RFC-027 §3's return-position refinement relies on it to declare the **return formal parameter
> name** (called a binder here)… **Without it, the type checker can only guess** that “a free
> variable in a constraint that is not in scope is the return-value formal parameter”; thus
> `(r: P(m))` would silently substitute the undeclared `m` as a binder as well (observed defect).

A syntax node is storing binder identity on behalf of the type layer.

## Target Design

### 5.1 Shape of the Target Representation

**Claim: a single representation means `Type` (formerly `ast::Type`) as the sole type structure;
`MonoType` is demoted to the type checker's internal working representation; and the `ir::Type`
alias is deleted.**

The three representations converge to **two roles**, but only one is a “type”:

```
唯一类型结构  Type  ─────────────────────────────┐
   (26 → 13 变体, 住在 types/ 而非 parser/ast.rs)  │
                                                  │  From<Type> for MonoType  (total, 无语义损失)
                                                  │  ← 唯一转换点 types/lower.rs
类型检查工作表示  MonoType  ──────────────────────┘
   (带 TypeVar / 替换态, 只在 typecheck 内部流转)
   ×
ir::Type 别名删除, BytecodeFunction.params / type_table 改用 MonoType
```

**Why not “merge into `MonoType`”** (this is the proposal most likely to be raised, and it is
rejected here):

1. `Type` carries `Span` (`ast.rs:430`, `458`, `464`, `478`, `499`, `490`, `533-540`, etc.), while
   `MonoType` does not. C3 in 07 requires “identical diagnostic codes and messages”—diagnostic
   positions must be traceable back to source code. Adding `Span` to `MonoType` would attach a pile
   of meaningless sentinel spans to monomorphized types.
2. `MonoType` contains `TypeVar` and substitution states (`types/substitute.rs:112`, and
   `pub fn unify` at `types/solver.rs:411`). These are **intermediate states of the type-checking
   solver**, not types themselves. Putting them in the sole type structure would require the IR
   construction layer to understand type variables.
3. `ast::Type::ConstExpr(Box<Expr>)` (`ast.rs:506`) and `ast::Type::Literal` (`ast.rs:476-482`) are
   **compile-time** concepts (RFC-027) and are lowered away in `MonoType`. Unifying on `MonoType`
   would require adding these syntactic forms back to it.
4. **The decisive counterargument**: elevating `MonoType` to the sole representation would make the
   L2 syntax layer depend on the L3 semantic layer's types. RFC-039 explicitly forbids L2 from
   depending on L3. One of this document's goals is to eliminate reverse dependencies, so choosing a
   solution that creates one would be self-contradictory.

**Why `ir::Type` must be deleted rather than “retained”**:

The `ir::Type` alias (the `pub use` line at the head of `ir.rs` before 6.2.2) caused
`BytecodeFunction.params` (`bytecode.rs:812`) and `return_type` (`bytecode.rs:814`) to use
`ir::Type`, while the serialization side used `MonoType` (`codegen/bytecode.rs:277-278`). The two
field types were connected by `file.type_table.into_iter().map(|t| t.into())` at `bytecode.rs:2339`
and the lossy `From` bridge at `bytecode.rs:2353-2390`.

**The sole reason the `From` bridge exists is that “the two sides have different field types.”**
Once `bytecode.rs:812`, `bytecode.rs:814`, `bytecode.rs:854`, and `image.rs:44` are uniformly
changed to `MonoType`, `From<MonoType> for IrType` loses its reason to exist and can be deleted
wholesale, eliminating the reverse reconstruction recorded in 2.2.

**Explicit non-goals**: do not move `Type` from `parser/ast.rs` to `sema/types/`. This phase only
adds `lower.rs` under `types/` as the sole conversion point and leaves the definition of `Type` in
place; the directory rename is performed at the end of P6 as an independent move batch under the
directory layering—at that point, `Type` belongs at the top-level `ast/type_.rs` (AST top-level
domain), while `sema/types/` is the home of the `MonoType` working representation.

### 5.2 Per-Variant Disposition Table for All 26 Variants

> **Implemented (2026-10-29)**: all 13 “delete” items in this table **have been
> implemented**—`ast::Type` was consolidated from 26 variants to 13 (13 deleted, 1 migrated, 12
> retained); both type bridges (reverse bridge B, `mono_to_ast_type`, and the two AST→AST
> substitutions) were **rewritten in the same batch**. See the task 6.3 commit message for measured
> figures, the 10-site disposition table, and the acceptance criteria.

> Disposition categories: **delete** (zero parser-forward construction), **retain** (has forward
> construction sites), **migrate** (semantics move to a different node).

> **Line-number convention**: the “Definition line” in this table is the variant's **original
> location before deletion** (from the 26-variant era; 6.3 deleted 13 of them); the match-site line
> numbers in the “Rationale” column use the same **pre-6.3 baseline convention** and are not updated
> as code shifts. This batch only re-anchors the definition lines of the **still-existing variants**
> (rows 14 / 26) to their implemented state and corrects the now-invalid consumer site in row 14.

| #   | Variant                                                            | Definition line  | Disposition                                | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| --- | ------------------------------------------------------------------ | ---------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `Name { name, span }`                                              | `ast.rs:428-431` | **Retain** (strengthened)                  | The parser's **sole** primitive-type exit (`types.rs:162-165`). After deleting the 12 primitive-type variants, all primitive types use it. A “semantic kind of name” annotation must be added (see 5.3)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 2   | `Int(usize)`                                                       | `ast.rs:432`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:699` is a match arm). Bit width is carried by the `Name` path in `from_builtin_name`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 3   | `Float(usize)`                                                     | `ast.rs:433`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:700` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 4   | `Char`                                                             | `ast.rs:434`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:701` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 5   | `String`                                                           | `ast.rs:435`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:702` is a match arm). **Note**: `bytecode.rs:2372`'s `IrType::String` consumes it, so that arm must be rewritten after deletion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 6   | `Bytes`                                                            | `ast.rs:436`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:703-706` are match arms). As above, `bytecode.rs:2373` consumes it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 7   | `Bool`                                                             | `ast.rs:437`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:707` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 8   | `Void`                                                             | `ast.rs:438`     | **Delete**                                 | The sole parser-forward construction site = error fallback `types.rs:836` (`_ => (Vec::new(), Type::Void)`, registered as an itemized exemption). That fallback is eliminated together with the error-path changes in 6.4                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| 9   | `Struct { body }`                                                  | `ast.rs:439-442` | **Retain**                                 | Has production consumers (`mono.rs:709`, `checker.rs:3167`, etc.)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 10  | `NamedStruct { name, name_span, fields }`                          | `ast.rs:443-447` | **Retain**                                 | Has a production construction site at `types.rs:364`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 11  | `Union(Vec<(String, Option<Type>)>)`                               | `ast.rs:448`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:743-746` are match arms); 2 AST→AST reconstruction sites (`function.rs:377`/`606`) are rewritten with 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 12  | `Enum(Vec<String>)`                                                | `ast.rs:449`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:747` is a match arm); all three categories total 0 (the only globally zero-construction variant). Enums use `Struct` + `TypeBodyItem`; this is unrelated to `MonoType::Enum(_) => IrType::Void` at `mono.rs:2378`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 13  | `Tuple(Vec<Type>)`                                                 | `ast.rs:450`     | **Retain**                                 | Consumed by `bytecode.rs:2374`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 14  | `Fn { params, return_type }`                                       | `ast.rs:463-466` | **Retain**                                 | Consumed by `src/frontend/core/types/mono.rs:960` (`From<ast::Type> for MonoType`) and `src/formatter/handlers/types.rs:36` (type-position rendering) (the original `bytecode.rs:2366` referred to `IrType::Fn` and disappeared with 6.2's `ir::Type` alias and lossy bridge); **the field reshaping `params: Vec<Type>` → `Vec<Param>` (names and types co-located) comes with 6.8.1 (declaration-driven comparison)**—the names in `Assign.signature_params` are carried forward this way (see 6.5.2). **Completed (2026-10-30)**: `Param` gained `anonymous`/`from_type`/`is_named`; unnamed parameters (pure type positions) are synthesized with an empty name, leaving this table's “net effect” unchanged; `Param` has a hand-written `Debug` implementation (unnamed parameters print with their carried type ⇒ zero IR snapshot drift, see 5.6) |
| 15  | `Option(Box<Type>)`                                                | `ast.rs:455`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:770` is a match arm); 2 AST→AST reconstruction sites (`function.rs:427`/`600`) are rewritten with 6.3.2. `types.rs:392-396` already explains that it uses the `Generic` path                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 16  | `Result(Box<Type>, Box<Type>)`                                     | `ast.rs:456`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:771` is a match arm); 2 AST→AST reconstruction sites (`function.rs:431`/`602`) are rewritten with 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 17  | `Generic { name, name_span, args }`                                | `ast.rs:457-461` | **Retain**                                 | The actual representation of `Result` / `Option` / `String` / `Bytes` uses it (`types.rs:397-399`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 18  | `AssocType { host_type, assoc_name, assoc_name_span, assoc_args }` | `ast.rs:463-471` | **Delete**                                 | Zero parser-forward construction (the syntax layer has no `::` associated-type production path); **2 production AST→AST reconstruction sites**: `function.rs:456` (`substitute_type_ast`) and `function.rs:623` (`substitute_type_in_ast`), rewritten with 6.3 (registered in 6.3.2). **Disposition unchanged**: the metric is forward direction; if associated-type syntax is enabled in the future, a new proposal at that time will define it                                                                                                                                                                                                                                                                                                                                                                                                         |
| 19  | `Sum(Vec<Type>)`                                                   | `ast.rs:472`     | **Delete**                                 | Zero parser-forward construction (`mono.rs:814` is a match arm); 2 AST→AST reconstruction sites (`function.rs:467`/`632`) are rewritten with 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 20  | `Literal { name, name_span, base_type }`                           | `ast.rs:476-482` | **Retain**                                 | Has a production construction site at `types.rs:571`; RFC-027 const generics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 21  | `Ptr(Box<Type>)`                                                   | `ast.rs:485`     | **Retain**                                 | Raw pointer type inside unsafe blocks                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 22  | `Ref { mutable, inner, span }`                                     | `ast.rs:488-492` | **Retain**                                 | Borrow notation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 23  | `MetaType { name_span, args }`                                     | `ast.rs:497-504` | **Retain**                                 | Has production construction sites at `types.rs:100` and `declarations.rs:573`; RFC-010                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 24  | `ConstExpr(Box<Expr>)`                                             | `ast.rs:506`     | **Retain (and mark as compile-time only)** | Has a production construction site at `types.rs:160`. It is the only variant in `Type` that embeds an `Expr`, and the IR layer must not carry it (see 6.1)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               |
| 25  | `Paren(Box<Type>)`                                                 | `ast.rs:518`     | **Retain**                                 | RFC-004 currying terminator; `split_curry` depends on its existence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 26  | `NamedParen { param, param_span, inner }`                          | `ast.rs:533-540` | **Migrate**                                | Semantics (the binder name) move to the type checker, while the AST retains only syntax. See 5.6. **Completed (2026-10-30)**: the node is retained; `checker/refinement.rs` explicitly extracts `param` as the binder; the `ast.rs` comment now says “parameter names belong to `Type::Fn.params`; this node only carries the return-position binder”                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |

**Net effect: 26 → 13 variants** (13 deleted, 1 migrated, 12 retained).

> **The reverse bridge and AST→AST reconstruction must be handled before deleting variants**:
> `function.rs:507-529` (`mono_to_ast_type`) recorded in 2.2 reconstructs the 7 variants in rows 2-8
> of this table; in addition, the AST→AST reconstruction recorded in 2.2.2 covers 5 variants / 10
> sites within the 13-variant list (2 each for Union/Option/Result/Sum/AssocType). Both categories
> of reconstruction sites must be processed in the same batch as 6.3.1; otherwise, the result is
> either a silent behavior change (see 6.3 #47) or a direct compilation failure.

> **How `AssocType` is handled**: **the disposition is unchanged**, and it is deleted according to
> that disposition (5.2 table row 18). The **metric follows the parser-forward direction**: zero
> forward construction holds (the syntax layer has no path that produces `::` associated types), so
> the disposition does not need to change and the variant does not enter the whitelist. The **2
> production AST→AST reconstruction sites** (`function.rs:456`'s `substitute_type_ast` and
> `function.rs:623`'s `substitute_type_in_ast`) were registered in 6.3.2 and rewritten with 6.3.
> T1's three-category breakdown (5.7) reproduced this conclusion (the 6.0.1 commit measured 26/26
> variants consistent).

### 5.3 `NameKind` and Elimination of the Synonym Table

**Problem**: `Type::Name { name: String }` uses an undifferentiated string to carry at least 4
meanings—concrete type / type variable / constraint name (operator interface) / predicate name.
`src/frontend/core/parser/statements/declarations.rs:500-501` must determine “is this a predicate?”,
lines `510-512` in the same file must determine “is this an operator interface?”,
`src/frontend/core/parser/ast.rs:971` must determine “is this an operator interface?”, and both
`name_used_as_type_in` (measured at 864) in the same file and `name_used_as_type` at
`declarations.rs:42` must determine “is this a type reference?”—all through string comparisons.

**Proposal: add a `kind` field to `Type::Name`, assigned once by the parser.**

```rust
// Target shape (illustrative; line numbers are post-change)
Name {
    name: String,
    kind: NameKind,   // New
    span: Span,
}

enum NameKind {
    Builtin,      // Built-in type name: Int / Float / Bool / ... → handled by from_builtin_name
    UserType,     // User-declared type name (including Generic's std.result / std.option)
    TypeVar,      // Type variable: T / K / V
    Constraint,   // Operator interface / constraint name: Add / Ord / ...
    Predicate,    // Compile-time predicate: Terminates / Sorted / ...
}
```

**Key design point: determining `NameKind` requires precisely the information the parser cannot
currently obtain** (the type environment, declared operator-interface table, and declared predicate
table). Therefore, this field **cannot be determined independently inside the parser**—it must be
assigned through an injected environment. This connects directly to 5.4.

**Disposition of the synonym table (implemented; finalized by the user on 2026-10-27)**:

`MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs:1121-1143`) **is retained, with its
semantics downgraded**. Before the change, it disambiguated the two equivalent AST representations;
after `Type::Int(64)` is deleted, “Int” has only one representation path, and it degenerates into
the **sole name→type resolution table**.

The reasons it cannot be deleted are:

- It is the **sole cut point** for standard-library type names and language built-in names (the
  signature strings in `src/std/*.rs`, `CONST_PARAM_TYPES`, and the LSP lists all use it as their
  reference).
- The `DateTime` arm records a real fix (#338 collateral issue: the return value of `now()` could
  not be passed to `format_time`)—it is a **semantic alias**, not the same kind of case alias as
  `Int`/`int`, so it was retained separately until P10 S11 (issue #513).

**Resulting disposition** (final metric = 15 built-in names; the temporary `DateTime` alias was
moved out with S11.1 (issue #513)—the bare name reports E1003/E1002):

| Category                                                                                                                                                                                                                                     | Before                                 | Disposition                                                                                                                                                                                                        |
| -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 15 built-in names                                                                                                                                                                                                                            | Mixed into 13 arms with aliases        | **One name per arm**: `Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` / `Int32` / `Int64` / `Float` / `Float32` / `Float64` / `Char` / `String` / `Bytes`                                              |
| Case and abbreviation aliases (`int` / `int64` / `i64` / `int32` / `i32` / `int16` / `i16` / `int8` / `i8` / `float` / `float64` / `f64` / `float32` / `f32` / `bool` / `char` / `string` / `str` / `bytes` / `void` / `never` / `datetime`) | Retained                               | **Delete** (22 spellings); **do not create a lexer alias table**—corpus measurement found 0 non-canonical names (see the design judgment at the end of this section), so syntax-layer compatibility is unnecessary |
| `()`                                                                                                                                                                                                                                         | Shared an arm with `Void`              | **Retain**—`()` is a spelling of `Void` (standard-library signature strings use `() -> Void`), not another type                                                                                                    |
| `DateTime`                                                                                                                                                                                                                                   | Shared an arm with the lowercase alias | Moved out (S11.1, issue #513—the alias arm was deleted, and the bare name reports E1003/E1002)                                                                                                                     |

**Net effect**: `from_builtin_name` = **14 match arms / 15 spellings / no aliases** (`()` shares an
arm with `Void`; the temporary `DateTime` alias was moved out with S11.1 (issue #513)). After
deleting 22 spellings, a non-canonical spelling in type position becomes a `TypeRef`, and
`TypeEnvironment::resolves_type_name` reports an unknown type—**it is no longer silently accepted**.
Previously, `add_builtin_types` also registered seven lowercase spellings (`int` / `float` / `bool`
/ `string` / `void` / `never` / `char`) in the type table, amounting to a second alias table; those
were deleted in the same batch.

This acceptance surface has **two permanent gates**:

1. Positive and negative unit cases in `src/frontend/core/types/tests/mono.rs` (the expected
   `MonoType` for each of the 15 names; the negative case already asserts
   `from_builtin_name("DateTime") == None`—`DateTime` no longer maps to `Int(64)`);
2. T2.5, the **“deleted spelling sentinel”** in `tools/type-tables --report`—if any of the 23
   entries (the 22 spellings deleted in 6.1.2 plus `DateTime` moved out by S11.1) is added back to
   the resolution table, the report immediately counts it as **unregistered drift** (there is no
   disposition that can be registered: that would be a rollback).

**Merging the two `name_used_as_type*` implementations**: the duplicate implementations recorded in
2.4 must be merged, or the kind information provided by `NameKind` will be bypassed by two
independent string-comparison implementations. The merged implementation is placed in
`parser/ast.rs` (the data source is near `Type`), and `declarations.rs` calls it; the `is_predicate`
short-circuit reads `NameKind::Predicate`, and the `Struct` / `NamedStruct` field recursion uses the
newer and more complete implementation at `ast.rs:894-905`.

**Ownership of `CONST_PARAM_TYPES`**: the const generic parameter name table `CONST_PARAM_TYPES`
(`src/frontend/core/parser/ast.rs`, measured 855-858) partially overlaps the full set in
`from_builtin_name` (see 2.3). After `NameKind::Builtin` is introduced, the check in
`extract_generic_param_names` (same file, measured 932) can become “`kind == Builtin` and the name
belongs to the acceptable const-parameter set,” explicitly connecting the two sources of knowledge;
the subset definition for const parameters is validated by the T2 gate (see 5.7).

> **Design judgment**: if `.yx` corpus files contain type annotations such as `i64` / `int`,
> normalizing them to `Int` changes the **diagnostic positions** of those files (though not the
> diagnostic codes). C3 permits this (messages and ordering may be normalized), but the baseline
> must be recorded in phase 1. **Measurement (P6 6.0, 2026-10-27)**: a full scan of `tests/yaoxiang`
> (316 `.yx` files) + `tests/yaoxiang-multifile` + `src/std` found **0 non-canonical names in actual
> type positions**; the 16 raw-word matches were adjudicated individually as 12 strings + 4 comments
> (both `i64` / `f64` occurrences were in comments). Therefore, 6.1's name normalization **does not
> change the diagnostic position of any corpus file**, and **there is no need to regenerate the
> baseline**.
>
> **Retest (P6 6.1 closeout, 2026-10-28)**: 6.1.1 rescanned using the finalized **22** spellings—the
> 2026-10-27 record used a **narrow metric** (counting only the 14 integer/float-family spellings
> and excluding namespace use in `src/std`, hence the “16 raw-word matches = 12 strings + 4
> comments”). The retest covered 393 files: 316 `.yx` files in `tests/yaoxiang`, 39 in
> `tests/yaoxiang-multifile`, and 38 in `src/std`; it found **308 matching lines**. There were only
> **2 type-position candidates, both inside `//` comments**
> (`tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx:5`'s `i64::MAX`, and
> `tests/yaoxiang/99-demos/compare_rust_side_by_side.yx:17`'s `-> f64`) ⇒ **still 0 actual type
> positions**. The remaining matches were adjudicated individually as string literals / comments /
> `std.string` module names and namespace access / `Json` variant names / `void` literals; **none
> was a type annotation**. The conclusion remains consistent with 6.0: 6.1's name normalization
> **does not change the diagnostic position of any corpus file**, and **there is no need to
> regenerate the baseline**.

### 5.4 Data Flow for Predicate and Type Names

**Current data flow** (closed loop inside the parser + 2 out-of-layer crossings):

```
ast.rs (extract_generic_param_names, :930)  ─┐
declarations.rs:509                          ─┴─→ typecheck::operator_interfaces::spec()   ✗
declarations.rs
  ├─ declare_predicate()      ← parser_state.rs:46（parser 自持，仅本遍已解析的声明）
  ├─ n == "Terminates"        ← 硬编码字面量（declarations.rs:499）
  └─ （上述越界调用）
```

**Target data flow** (injected, with no out-of-layer crossings):

```
L1 编排层（入口处一次性构造）
   │  ① 编译内置运算符接口表
   │  ② 编译 std 的 .yx 声明 → 谓词名集合
   ▼
TypeEnvProbe（trait，定义在 L2，src/frontend/core/parser/probe.rs）
   │  fn is_predicate(&self, name: &str) -> bool
   │  fn is_constraint(&self, name: &str) -> bool
   ▼
ParserState（parser_state.rs:46/54 处扩展，改为委派给 probe）
   ▼
declarations.rs:498-511 与 ast.rs:930 改为
   let is_predicate_app = |n: &str| state.probe().is_predicate(n);
   if state.probe().is_constraint(n) { ... }
```

**Per-file changes**:

| File                                                                                                                | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `src/frontend/core/parser/probe.rs` (new)                                                                           | Define `trait TypeEnvProbe`, providing four pure query methods: `is_constraint` / `is_predicate` / `kind_of` / `knows_builtin_types`. **The trait is defined in L2 and implemented by L3**—this is legitimate dependency inversion. **The implemented method names are authoritative** (the original design's `is_type_var` / `is_builtin_type` were not adopted: a type variable's identity is structurally determined by its declaration position, not by its name, so no such criterion is provided; built-in-name classification is instead provided by `kind_of`, and `knows_builtin_types()` declares whether this probe holds the built-in type-name table) |
| `src/frontend/core/parser/parser_state.rs:46-58`                                                                    | Retain `declare_predicate` / `is_predicate_name` (for the current pass's accumulation); add a `probe: &'a dyn TypeEnvProbe` field and a `probe()` accessor (**a borrow rather than a `Box`**). **The implemented state also adds a `kind_of()` accessor**—predicates declared in the current pass take priority, and all others are delegated to the probe, making this the sole entry point for name classification                                                                                                                                                                                                                                               |
| `src/frontend/core/parser/statements/declarations.rs:498-499`                                                       | Delete `n == "Terminates"`; use `state.probe().is_predicate(n) \|\| state.is_predicate_name(n)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `src/frontend/core/parser/statements/declarations.rs:508-511`                                                       | Delete the `crate::frontend::core::typecheck::operator_interfaces::spec(n)` call; use `state.probe().is_constraint(n)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| `src/frontend/core/parser/ast.rs:930`                                                                               | Delete the `crate::frontend::core::typecheck::operator_interfaces::spec(name)` call. `ast.rs` is the definition site for `Type` / `Expr` / `StmtKind` and should not hold an environment dependency—this function must instead accept a `&dyn TypeEnvProbe` parameter (see below)                                                                                                                                                                                                                                                                                                                                                                                  |
| All **40** parser construction sites (`ParserState::new` is the sole constructor; **4 production + 36 test sites**) | Accept a `probe: &'a dyn TypeEnvProbe` parameter. The **default implementation `NullProbe` (all results false)** keeps parser unit tests unaffected; the default production probe is `BuiltinProbe` (the compiler's built-in closed set), with injection seams `parse_with_probe` / `parse_expression_with_probe`. (The original design's “5 construction sites” was a pre-survey estimate; the measured number was 40—`Parser::new` does not exist, and `ParserState::new` is the only constructor)                                                                                                                                                               |

**The `extract_generic_param_names` signature issue**: `ast.rs:891`'s
`pub fn extract_generic_param_names(params: &[Param]) -> Vec<GenericParamName>` is a free function
that accepts no context. After deleting the out-of-layer call at `ast.rs:930`, it needs the
`is_constraint` decision, so its signature must add `probe: &dyn TypeEnvProbe`. Callers (including
`parser/tests/ast.rs`) must pass `&NullProbe` accordingly.

**When `NameKind` is assigned**: when `types.rs:162-165` constructs `Type::Name`, use
`state.probe()` to assign `kind`, fixing it once so that all later match arms no longer perform
string comparisons.

**This eliminates all 3 entries from RFC-039 route table C**—2 of them already concerned only
parser-internal functions under the metric in 2.4; the genuine cross-layer references are the 2
sites at `declarations.rs:509` and `ast.rs:930`, both covered by this section.

### 5.5 Merging `Expr::FnDef` (Completed: 2026-10-30)

**Claim: delete `Expr::FnDef`; function definitions uniformly use `Expr::Lambda` +
`StmtKind::Assign`.** This path was **already the active path** (`pratt/nud.rs` constructs
`Expr::Lambda`, and `parser/statements/declarations.rs` constructs `StmtKind::Assign`; see 2.6); the
`FnDef` branch was a parallel implementation that never executed.

**Completed state**: the variant definition and all **15** production consumer arms were **deleted
in the same batch** (Rust's exhaustive `match` makes “definition + missing arms” an atomic unit; see
“Registration ①” in the task 6.5 commit message). Baseline consumer sites are categorized by form as
follows:

| Category                                                                       | Count | Disposition                                                                                            |
| ------------------------------------------------------------------------------ | ----- | ------------------------------------------------------------------------------------------------------ |
| Variant definition                                                             | 1     | Delete                                                                                                 |
| Exhaustive match arms (`Expr::span()` / `expr_end_line()` / `get_expr_span()`) | 3     | Delete (otherwise compilation fails)                                                                   |
| Non-exhaustive match arms + or-patterns with `_ => Span::dummy()`              | 10    | Delete (after deletion they fall through to the fallback; retaining them would leave a silent surface) |
| Non-exhaustive `if let`                                                        | 2     | Delete (after deletion they can never match, with no error or warning)                                 |
| Test construction sites                                                        | 3     | Rewrite as `Expr::Lambda` + `Assign` (do not delete the cases)                                         |

**No behavior change**: `Expr::Lambda` has `params: Vec<Param>`, `body: Box<Block>`, and `span`,
isomorphic to the first three fields of `FnDef`; the `name` field unique to `FnDef` has no use at
the `Expr` layer (the name lives on `StmtKind::Assign.target`).

**Risk and mitigation (originally planned, implemented)**: the 2 non-exhaustive `if let` sites
become impossible to match after the change—no error and no warning. The mitigation is
**compile-time assurance**: after the variant is deleted, any future `if let Expr::FnDef` fails to
compile because the variant no longer exists, so **no gate is needed**.

**Per-location disposition table, test migration, and measured figures**: see the task 6.5 commit
message.

### 5.6 Disposition of `signature_params` and `NamedParen` (Implemented: 2026-10-30)

**Delete `signature_params: Vec<Param>` from `StmtKind::Assign` / `StmtKind::TypeDefinition`.**

Rationale: its reason for existing (the original comment at `ast.rs:244`) was “for typechecker
`classify_generic_params` use”—a **dedicated slot reserved by the statement AST for the type
checker**, redundantly transporting another representation of the parameters.

**The implementation convention differs from this section's initial draft in one critical way**
(corrected after phase 1 verification): the initial draft proposed “recalculate `Lambda.params` in
place,” but `Lambda.params` contains the **already filtered** value-parameter list (type-position
and constraint-position parameters removed), while `classify_generic_params` /
`extract_generic_param_names` need the **unfiltered** original signature list. The actual
implementation therefore moves the names into the sole carrier first, then deletes the old fields:

1. 6.8.1 first reshapes `Type::Fn.params` from `Vec<Type>` to `Vec<Param>` (names and types
   co-located, reusing the existing `Param`—no second structure and no parallel arrays);
2. 6.5.2 then deletes the two `signature_params` fields: `Assign` obtains them from
   `type_annotation`, and `TypeDefinition` instead carries the declaration signature
   `type_annotation: Option<Type>` (the same carrier as `Assign`);
3. The sole access point, `Type::fn_params_flat`, flattens the `Type::Fn` chain (expanding each
   curried group in order and treating `Paren`/`NamedParen` as transparent); the `NamedParen` binder
   is not included and is explicitly interpreted by the type checker (see below).

> **Risk-verification conclusion**: the initial draft's concern about the “unfiltered vs. filtered”
> difference was valid—but it was **not a problem**: the flattened result and the old
> `signature_params` are element-for-element from the same source (the same `Param` nodes), so
> generic-classification results do not change. The evidence is 356/356 corpus files, zero drift
> across 216 IR snapshots, and a fully green `cargo test --all` (recorded in the task 6.5 commit
> message). The initial draft's proposal to use `Lambda.params` would have changed
> generic-classification results and **was not adopted**.

**`Type::NamedParen` (`ast.rs:533-540`) → retain the node and move binder semantics out (Completed:
6.5.2, 2026-10-30).**

The comment at `ast.rs:518-532` records its **sufficient reason for existing** (see 2.7): if `r` is
lost in `(r: P(m))`, the type checker can only guess that “a free variable in a constraint that is
not in scope is the return-value formal parameter,” and will **silently substitute the undeclared
`m` as a binder as well** (marked as an “observed defect” in the comment).

Therefore, it **cannot simply be deleted**—that would reintroduce an already-fixed correctness
defect. The correct disposition is:

1. Retain `NamedParen { param, param_span, inner }` as a **pure syntax node**; `param`/`param_span`
   carry source facts only and do not bear type-layer binder semantics.
2. Binder interpretation moves to the **type-check layer**: when consuming `NamedParen`, the type
   checker **explicitly** extracts `param` as the binder (at
   `src/frontend/core/typecheck/checker/refinement.rs:421`). This is “reading a syntax node's
   field,” the same kind of operation as the `Expr` embedded in `ConstExpr`—the syntax node provides
   facts, and the semantic layer performs interpretation.
3. Rewrite the comment from “the type checker can only guess” to “parameter-position formal names
   belong to `Type::Fn.params`; this node only carries the **return-position** binder.”

> **Path correction**: `sema/` in the initial draft of this section is the **target** directory name
> after the rename; the repository's current semantic-layer directory is
> `src/frontend/core/typecheck/` (the rename belongs to the 6.7 batch and has not yet been
> performed). Code paths in this document are consistently written against the pre-rename current
> paths (see “Directory Renaming and the Paths in This Document”).

**Why this is a “migration” rather than a “deletion”**: the syntax tree must be able to represent
source code without loss. `r` genuinely exists in the source, so the AST cannot pretend it does not.
The problem is not the node's existence, but that **responsibility for semantic interpretation was
not explicitly defined**.

### 5.7 Generation-Time Gates for Type Tables

**The reference implementation has already been verified in this repository**: `build.rs:19-37`
invokes `parse_registry` / `validate` from `tools/code-tables`, checking the 145 error codes for
uniqueness, tier, and zh completeness, and directly `panic!`s to reject compilation when `is_ok()`
is false; `build.rs:39-54` then compares the RFC-013 markdown code table item by item, also
`panic!`ing on a mismatch. **RFC-013 documentation and code therefore always remain
consistent**—`tools/code-tables/Cargo.toml:15-16` has only one `serde_json` dependency, and the
validation logic uses text-level parsing rather than syn.

The type tables currently have **no similar gate**. The mechanism added by this document can
directly follow the same form.

**New crate**: `tools/type-tables` (`Cargo.toml` depends only on `serde_json`, symmetric with
`code-tables`). The checks are as follows (the T3 column was removed on 2026-10-30, but the removal
record is retained):

| #                                                              | Check                                                                                                                                                                                                                                                                                                                                                                                                                    | Input                                                                     | Failure condition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Remedy                                                                                                                                                                                                                                                                                                                                                                                      |
| -------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **T1 Construction-site breakdown**                             | Scan the variants of `pub enum Type` in `src/frontend/core/parser/ast.rs`; under `src/`, count each variant's construction sites in **three separate categories** (① parser-forward ② AST→AST reconstruction ③ reverse-bridge reconstruction; excluding `tests/` and `*/tests/*`). Reconstruction locations (②③) are driven by the `REBUILD_FUNCTIONS` table in `scan.rs` and reconciled item by item against the source | Variant inventory + three-category match tables + reconnaissance baseline | ① A variant has **zero forward construction** and is not registered; ② a registered variant gains a forward construction site; ③ a registered wildcard-arm fallback exemption no longer matches; ④ an **unregistered wildcard-arm fallback site** exists (fallback exemptions are registered individually and must not be generalized to every wildcard arm); ⑤ **Reconnaissance baseline (T1.6) drift**: a variant's total/forward/AST→AST/reverse-bridge counts differ from `SCOUT_BASELINE` (decision 2A); ⑥ **The reconstruction-location registry differs from the source**: a registered reconstruction function has no same-named `fn` in the source (renamed/deleted without synchronization); ⑦ **Metric and baseline are from different generations**: the current `REBUILD_FUNCTIONS` differs from the frozen metric snapshot `SCOUT_BASELINE_CALIBER` (metric revision) (6.6.3) | Delete the variant; or register the rationale / delete the stale registration (see 5.2 and `REGISTERED_ZERO_FORWARD`); refresh `SCOUT_BASELINE` with reproducible evidence when the baseline drifts (including construction-site `file:line`); when changing the metric, refresh the metric snapshot and baseline figures in the same batch; keep the registry synchronized with the source |
| **T2 Synonym table and repository-wide name-list consistency** | The `from_builtin_name` match table in `types/mono.rs` + `CONST_PARAM_TYPES` in `sema/probe.rs` (moved back from `parser/ast.rs` to L3) + the LSP built-in type-name list at `src/lsp/world.rs:182`                                                                                                                                                                                                                      | Three tables                                                              | A type name exists in one table but is not recognized by another (compared according to each table's semantic mapping rules); **there is also T2.5, the “deleted spelling sentinel”**: adding back any of the 22 deleted spellings reports red                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `type-tables --fix` fills the gaps in both directions                                                                                                                                                                                                                                                                                                                                       |
| ~~**T3 Built-in type names consistent with RFC-011**~~         | Originally planned: the canonical-name set in `from_builtin_name` + the type table in `docs/src/rfc/accepted/011-generic-type-system.md`                                                                                                                                                                                                                                                                                 | —                                                                         | **Removed following the 2026-10-30 user decision (the comparison target does not exist)**: RFC-011 is a generic type-system design and its body has no table with “built-in type names” as columns                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | — (not applicable; see the explanation after the table)                                                                                                                                                                                                                                                                                                                                     |
| **T4 Exhaustive `Type → MonoType` conversion**                 | The `Type` variant inventory vs. the match arms in `types/lower.rs`                                                                                                                                                                                                                                                                                                                                                      | Two tables                                                                | A variant has no corresponding arm, or an arm has no corresponding variant                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Add the arm / delete the arm                                                                                                                                                                                                                                                                                                                                                                |

> **T3 removal and T2 coverage (2026-10-30 user decision)**: T3's **comparison target does not
> exist**—RFC-011 is a generic type-system design and its body has no table with “built-in type
> names” as columns. The initial implementation therefore had to treat “every token in all markdown
> table rows that is wrapped in inline code and is an identifier beginning with an uppercase letter”
> as the documentation-side metric. Its output was necessarily an empty-shell difference requiring
> no disposition (16 registered entries: 3 documentation-only + 13 code-only, none of which could be
> adjudicated as true or false). Consequently, the check, its 16 registrations, and the
> corresponding `--report` / `--json` output sections were **deleted in the same batch**, with no
> code-side placeholder left behind.
>
> **The only carriers of built-in type names are the three code-side lists, all of which are now
> reconciled name by name by T2**: ① `from_builtin_name` (`src/frontend/core/types/mono.rs`;
> acceptance surface = 15 canonical names, no aliases—the temporary `DateTime` compatibility alias
> was moved out with S11.1 (issue #513); `--report` T2.1 measured “14 arms / 15 spellings,” with the
> first spelling in each arm being canonical; the 22 in-implementation spellings deleted in 6.1.2
> and the moved-out `DateTime` are guarded by the 23-entry T2.5 sentinel); ② `CONST_PARAM_TYPES`
> (`src/frontend/core/sema/probe.rs:57`—moved to L3; semantically a **subset of ①**, check ID C1); ③
> the LSP built-in type-name list (`src/lsp/world.rs`; semantically a **superset of ①'s canonical
> names**, check IDs C2 / C3). No corresponding documentation-side list is established: the
> authoritative insertion point for a new built-in name is ①, and T2 reports gaps in ②③ as
> **unregistered drift**.

**T4 implementation note**: Rust's exhaustive match already guarantees the “variant → arm” direction
at compile time. T4's value lies in the **reverse** direction—detecting stale arms in `lower.rs`
that point to deleted variants (such code would fail to compile when the variant was deleted, so T4
is effectively redundant). **T4 is therefore downgraded to a CI assertion** (a successful
`cargo build` means it passes) and does **not** enter `build.rs`'s `panic!` path. **T1/T2 are the
two items that genuinely require text parsing** (T3 has been removed, see above).

**T1's failure form (6.6.2, 2026-10-30 user decision 2A)**: T1 changed from “report only” to a
**hard build failure**—`build.rs` calls `type_tables::build_gate(root)`: `Ok(summary)` prints one
`cargo:warning` line (an informational line, not a violation), while `Err(details)` directly
`panic!`s to reject the build. **All six violation categories use the same failure path** (see ①–⑤
and ⑦ in the table above; ⑥ is the scanning-layer failure path “the reconstruction-location registry
differs from the source,” and, like the newly added cross-generation metric check in 6.6.3, fails
directly but is not counted as a gate-violation category). Each error includes the **variant name**
and the construction site / fallback site / variant definition line as `file:line`—baseline drift
now does too (following the 6.6.3 F1 review: previously there were only numbers, leaving readers
without a location to inspect). Failure of the scan itself (file-parsing failure or incomplete
metric) also counts as failure and **must not be downgraded to “pass”**. **The registration
mechanism is retained with empty tables**: `REGISTERED_ZERO_FORWARD` and `DEAD_VARIANTS_03` are now
empty tables (after 6.3 deleted the 13 dead variants, no zero-construction variants remain). T1.7's
“registered but no longer valid / exemption did not match” warnings and injectable reconciliation
(`*_with(registry)`) continue to work—a newly added zero-construction variant must be deleted or
have its rationale registered, or the build fails.

**Single source for reconstruction locations (6.6.2, user decision 1A)**: the classification of the
second category / reverse bridges is driven by the `REBUILD_FUNCTIONS` table in `scan.rs` (**file +
function name → category**). `Type::without_fn_param_names` (the fidelity-preserving reconstruction
introduced in the 6.5 batch: recreating an existing AST type to remove type-position parameter
names, with its sole consumer normalizing before entering IR in `ir_gen.rs`; **removed with the
IR-carrier narrowing in 6.6.12**, along with its registration and metric snapshot) belongs to the
**second category, AST→AST reconstruction**. Previously it was counted as parser-forward,
artificially adding 1 to the forward count for 11 variants (`Name` / `ConstExpr` use `self.clone()`
and therefore do not produce a site). The registry is reconciled **item by item** against the
source: if a registered function has no same-named `fn` in the source, the scan reports an error
directly and **must not silently fall back to forward classification** (otherwise, after a rename or
deletion, reconstruction sites would masquerade as construction sites).

**The baseline numbers pin down two things (6.6.3 review F1/F2)**:

1. **The source tree**—`SCOUT_BASELINE_REV`: the same source tree is a prerequisite for comparing
   point counts;
2. **The metric**—`SCOUT_BASELINE_CALIBER_REV` + `SCOUT_BASELINE_CALIBER` (the frozen snapshot of
   `scan.rs::REBUILD_FUNCTIONS` at that revision, recorded as “file + function → category key”). The
   snapshot deliberately **does not share a table with the registry**, precisely so that a metric
   change becomes detectable: if they shared a table, both would change together and the gate could
   never observe the metric change.

The gate performs machine-based reconciliation between the snapshot and the current registry
(`baseline::caliber_drift`, modeled after `scan::missing_rebuild_functions`): adding or deleting a
reconstruction function, or changing a function's category, reports “**metric and baseline are from
different generations**” (including the metric revision and itemized differences), and **skips**
baseline-drift comparison—point counts across different metrics are not comparable, and continuing
to compare them would disguise “the metric changed” as “the numbers drifted.” The T1.6 section of
the `--report` body prints the baseline revision and **metric revision**, so readers of a read-only
report or script runners can independently reproduce the calculation using those two revisions.

**T1's two implementation difficulties and mitigations**:

1. **Distinguishing construction sites from match arms** requires syntax analysis. The repository
   root `Cargo.toml` has **no `syn` dependency**, and neither does `tools/code-tables`. Mitigation:
   - **Preferred**: add `syn` to `tools/type-tables` (only that crate; the root crate remains
     unchanged). `syn` is standard practice, and the gate crate is independent of the compiler.
   - **Fallback**: reuse the existing `tools/extract_arm.py` line-level heuristic (an existing
     repository tool)—a construction site is to the right of `= ` or in a function-argument
     position, whereas a match arm is to the left of `=>`. Use the number of `=>` occurrences as an
     approximation.
   - **Conservative starting point (completed in this order)**: when T1 first launched, it **only
     reported and did not fail** (`cargo:warning`), taking one full baseline over the unmodified
     code to confirm that the heuristic was sound before switching to `panic!`—from 6.0.1 it only
     reported, and on **6.6.2 (2026-10-30) it switched to `panic!`**; by the time it became strict,
     the baseline had already been refreshed under the same metric to 13/13 consistent rows. This
     matches the handling principle that “an early CI gate may initially be red and requires a
     baseline to be established first.”
2. **Reverse bridges and AST→AST reconstruction sites must be classified separately**. Section 2.2
   records the two `MonoType → ast::Type` reconstructions at `bytecode.rs:2353-2390` and
   `function.rs:507-529`; 2.2.2 records the two AST→AST replacement functions in `function.rs` (15
   variants / 28 sites, including 5 variants / 10 sites in the 13-variant list). If T1 combines them
   with forward construction, `Int` / `Float` / `Bool` / `Char` / `Void` / `String` / `Bytes` and
   `Union` / `Option` / `Result` / `Sum` / `AssocType` will be classified as having construction
   sites and exempted from deletion, directly contradicting the disposition table in 5.2. T1's
   report must list the three construction-site categories separately, and **fallback exemptions
   must apply only to individually registered entries** (currently only `Void`'s parser error
   fallback at `types.rs:836`), not to every wildcard arm.

**Gate coverage (implemented, 6.6.2, 2026-10-30 user decision 2A)**: `build.rs` calls
`type_tables::build_gate(root)` immediately after the `code-tables` validation block, following the
same `panic!`-rejects-build form: `Ok(summary)` prints one `cargo:warning`, while `Err(details)`
invokes `panic!("Type-table gate T1 failed (build rejected): …")`. **All six violation categories
use the same failure path**: zero-construction variant not registered / registered variant has
gained a forward construction site / registered exemption did not match / unregistered wildcard-arm
fallback / **metric and baseline are from different generations** / **reconnaissance baseline (T1.6)
drift**. Each error includes the variant name and the construction site, fallback site, or variant
definition line as `file:line` (drift entries include construction-site locations starting in
6.6.3). Failure of the scan itself (such as a file-parsing failure) also counts as failure and
**must not be downgraded to “pass.”**

### 5.8 Type Identity

The identity of a nominal type is its **canonical path**, not its bare name. There is only one
encoding of identity: the type layer's `Nominal` (wrapping `TypePath`), plus the binding layer's
`DefPath` plus the current compilation's `DefId`; `DefPath::project` is the sole qualified-name
projection, and projection is one-way (it must not split identity strings on dots or truncate them
and then reverse the identity).

The carriers (`src/frontend/core/types/mono.rs` and `identity.rs`) are:

- `StructType.identity`, `EnumType.name`, `MonoType::Generic.name`, and `MonoType::TypeRef` carry a
  `Nominal`;
- `StructBody.interfaces` stores interface identities;
- a flat path with `module=""` represents a built-in, type parameter, or synthetic name;
- every type declared through `TypeDefinition` must carry a module, with no exception for std; a
  name that was never declared (a phantom name) does not constitute an identity.

Equality = identity + type arguments. `StructType`'s field table is calculated on demand by
`apply_params` from the shared `StructBody` and is not inlined into the type value; anonymous
structures are compared structurally. Diagnostics display bare names by default; when the same
diagnostic contains names with the same spelling but different identities, the relevant types use
qualified names.

Method identity follows the same source: the method-table key is a `DefPath`, typecheck resolves it
through the single entry point `sema::import_face`, and IR only reads the resolved projection. For
user-visible semantics, see
[Language Specification §2.3](../../reference/language-spec/type-system.md).

## Detailed Design

### 6.1 Type-System Impact

| Impact area                                                  | Assessment                                                                                                                                                                                                                                                                                                                                                              |
| ------------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Type inference (`inference/`)                                | **No impact**. Inference consumes `MonoType` throughout and does not touch `ast::Type` variants                                                                                                                                                                                                                                                                         |
| Solver (`types/solver.rs`)                                   | **No impact**. `pub fn unify` (`solver.rs:411`), `substitute` in `types/substitute.rs:112`, and `substitute` in `types/mono.rs:649` all operate on `MonoType`                                                                                                                                                                                                           |
| Constant evaluation (`types/eval/`)                          | **No impact**. `eval/const_eval.rs` (1128 lines), `check_structural_termination` in `eval/dependent_types.rs` (at `478`), and `unify` in `eval/reducer.rs:572` all operate on `MonoType`                                                                                                                                                                                |
| Monomorphization (`middle/passes/mono/`)                     | **Changed (2026-10-29)**. Eight matches of `AstType::NamedStruct` / `AstType::AssocType` at `mono/function.rs:358`, `362`, `451`, `456`, `554`, `558`, `618`, and `623` were synchronized—the disposition of `AssocType` is deletion. **`mono_to_ast_type` at `function.rs:507-529` was also changed** (see #47 in 6.3, using `canonical_name` + structural write-back) |
| IR construction (`middle/core/ir_gen.rs`)                    | **Completed (2026-10-30)**. The `named_struct` match was consolidated with 6.3; the former `let params: Vec<MonoType>` that directly read `signature_params` now obtains its values by flattening through `Type::fn_params_flat` (the conclusion in 5.6: an unfiltered list from the same source as the old field)                                                      |
| Bytecode serialization (`middle/passes/codegen/bytecode.rs`) | **Needs changes**. `type_id_to_monotype` at `codegen/bytecode.rs:492-495`, the encoding loop at `351-352`, and assembly at `632`                                                                                                                                                                                                                                        |
| Interpreter (`backends/interpreter/`)                        | **Needs changes**. `image.rs:44`'s `type_table: Vec<ir::Type>` becomes `Vec<MonoType>`; `repl/eval.rs:369-370` formats type names by `type_table` index, and the element-type change affects the `{:?}` output format                                                                                                                                                   |
| RFC-027 compile-time types                                   | **Needs changes**. `Type::ConstExpr` is retained but marked **compile-time only**; it disappears after `Type → MonoType` (`types/lower.rs`) and is never visible to IR                                                                                                                                                                                                  |

**IR type discipline (to be inherited by 04-ssa)**: after convergence, IR type annotations may use
only the **resolved subset** of `MonoType`. `Type::ConstExpr` / `Type::Literal` / `Type::MetaType` /
`Type::Paren` / `Type::NamedParen` are **compile-time-only** variants and must not appear in
`BytecodeFunction`, instruction operands, or `type_table`. This discipline should be enforced by the
“type consistency” invariant of the first validator layer in 07. `ast::BinOp::Assign` /
`ast::UnOp::Deref` (2.5) are analogous expression-side forms—they may appear inside `ConstExpr`, and
therefore must likewise be prevented from descending into IR type annotations.

### 6.2 Runtime Behavior

**This document does not change any runtime behavior.** The basis is:

1. The 13 deleted variants have no construction sites in the **parser-forward** direction (`Void`'s
   single forward site was an error fallback—**that fallback has been changed to `Type::Name{"()"}`
   and the gate exemption has been cleared**, so there are now no forward construction sites) ⇒ the
   parser does not produce them (the reverse bridge and AST→AST reconstruction dispositions are #28
   / #47 in 6.3 and the 10 sites in 6.3.2, all implemented).
2. `ir::Type` is an alias of `ast::Type` ⇒ changing it back to `MonoType` does not change the set of
   types, only the **carrier**.
3. The **loss** of `From<MonoType> for IrType` (8 variants → `Void`) no longer occurs after the
   change—this **may** change the behavior of some programs (types that were previously lost are now
   retained). **This is the only direction in which behavior changes, and it is a fix rather than a
   regression**, but 07's third-tier corpus differential must confirm that there is no regression.

**Semantic change points requiring particular attention**:

| Location                | Current state                                                                                 | After convergence                              |
| ----------------------- | --------------------------------------------------------------------------------------------- | ---------------------------------------------- |
| `bytecode.rs:2371-2376` | `Generic` other than `String`/`Bytes`/`Tuple` → `IrType::Void`                                | Retain the real `MonoType::Generic`            |
| `bytecode.rs:2378-2385` | `Struct`/`Enum`/`Ref`/`TypeVar`/`TypeRef`/`Union`/`Intersection`/`AssocType` → `IrType::Void` | Retain the real `MonoType`                     |
| `bytecode.rs:2386-2387` | `_ => IrType::Void` fallback                                                                  | **Delete** (an exhaustive match is sufficient) |

> **Design judgment**: the fact that all 8 variants currently collapse to `Void` means that **every
> code path dependent on signature bytecode (the interpreter's arity/type checks and the
> serialization format) currently sees `Void`**. After convergence, these locations see the real
> types. **This is the only possible source of behavioral change in this document, and its direction
> is “restore correct information.”** If the corpus differential finds a difference, it should be
> treated as **exposing an existing defect**, not as a regression introduced by this document—the
> method is to construct a `.yx` program containing a `Ref` parameter and compare `dump_bytecode`
> before and after the change.

### 6.3 Compiler Change List

| #   | File                                                                   | Line                                             | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Category                 |
| --- | ---------------------------------------------------------------------- | ------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------ |
| 1   | `src/frontend/core/parser/ast.rs`                                      | `435-438`, `448-449`, `455-456`, `472`           | Delete the `String`/`Bytes`/`Bool`/`Void`/`Union`/`Enum`/`Option`/`Result`/`Sum`/`Int`/`Float` variants (**Completed: 2026-10-29**—all 13 variants deleted, and `ast::Type` consolidated to 13 variants)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Pure deletion            |
| 2   | `src/frontend/core/parser/ast.rs`                                      | `428-431`                                        | Add a `kind: NameKind` field to `Name`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Data flow                |
| 3   | `src/frontend/core/parser/ast.rs`                                      | `37-43` (original variant location, **deleted**) | Delete `Expr::FnDef` (**Completed: 2026-10-30**—the variant definition and all 15 production consumer arms deleted in the same batch, with zero references remaining within `src/`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Pure deletion            |
| 4   | `src/frontend/core/parser/ast.rs`                                      | `244-245`                                        | Delete `Assign.signature_params` (**Completed: 2026-10-30**—the same-named field was also deleted from `TypeDefinition`, which now carries `type_annotation`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Pure deletion            |
| 5   | `src/frontend/core/parser/ast.rs`                                      | `1026` (original arm location, **deleted**)      | Delete the `Expr::FnDef` or-pattern                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Follows #3 (completed)   |
| 6   | `src/frontend/core/parser/ast.rs`                                      | `519-532`                                        | Change the `NamedParen` comment to “syntax provides the binder name; semantic interpretation is in the **type-check layer**” (**Completed: 2026-10-30**—the comment was changed to “parameter names belong to `Type::Fn.params`; this node only carries the return-position binder”; `sema/` in the initial draft is the target directory name after the rename, while the repository's current directory is `src/frontend/core/typecheck/`)                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Documentation            |
| 7   | `src/frontend/core/parser/ast.rs`                                      | After `795-814`                                  | Add `pub enum NameKind`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Addition                 |
| 8   | `src/frontend/core/parser/probe.rs`                                    | New                                              | Add `trait TypeEnvProbe` + `NullProbe` (**Completed: 2026-10-29**—the implemented state also has `BuiltinProbe` and `NameKind`; the trait methods are `is_constraint` / `is_predicate` / `kind_of` / `knows_builtin_types`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Addition                 |
| 9   | `src/frontend/core/parser/parser_state.rs`                             | `46-58`                                          | Add the `probe` field and accessors (**Completed: 2026-10-29**—the field is `&'a dyn TypeEnvProbe`, and the accessors are `probe()` and `kind_of()`; `ParserState::new` is the sole constructor, and **all 40 construction sites are wired up**: 4 production + 36 test)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Data flow                |
| 10  | `src/frontend/core/parser/statements/types.rs`                         | `162-165`                                        | Use `state.probe()` to assign `NameKind` (**Not done**: 6.4 introduced only the **classification enum + probe queries**, without changing the structure of `Type::Name`—fielding it would affect every production/test construction site and require the reverse bridge `mono_to_ast_type` to faithfully write back `kind`, necessitating regeneration of IR snapshots and corpus baselines and conflicting with this batch's C3 surface (zero drift); reconsider adding the `NameKind` field when a second consumer appears)                                                                                                                                                                                                                                                                                                                                                                      | Data flow                |
| 11  | `src/frontend/core/parser/statements/types.rs`                         | `392-396`                                        | Update the comment (`Result`/`Option` use `Generic`, already consistent with the facts; only add a note about the deleted variants)—**not done**: 6.4 did not change `types.rs` (the change surface in that file belongs to the fallback changes in 6.3), so this line remains for a later batch together with #10                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Documentation            |
| 12  | `src/frontend/core/parser/statements/types.rs`                         | `836`                                            | Delete the `_ => (Vec::new(), Type::Void)` fallback and replace it with an explicit error return—**the fallback was changed to a let-else that explicitly returns `Type::Name{"()"}`** (`Void` was deleted; semantics and formatter output remain byte-for-byte identical), but **the “replace it with an explicit error return” half was not done**—the original plan deferred it to 6.4's error-path changes, but **6.4 did not take over this path** (6.4 only handled injection of type-name dependencies and did not change `types.rs`) ⇒ **6.5 did not take it over either** (that batch only performed representation reshaping and left the fallback path unchanged) ⇒ **it moved to 6.6**, where it is registered in row 6.6.1 of 09. This path is syntax-reachable (`semantic_tokens`'s `Name` arm records one extra dummy-span token; the corpus has 0 matches, so there is zero drift) | Behavior                 |
| 13  | `src/frontend/core/parser/statements/declarations.rs`                  | `498-499`                                        | Delete `n == "Terminates"` and use `state.probe().is_predicate(n)` (**Completed: 2026-10-29**—the implemented state reads `NameKind::Predicate` through `ParserState::kind_of`: predicates declared in the current pass take priority, and all others are delegated to the injected probe)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Reverse dependency       |
| 14  | `src/frontend/core/parser/statements/declarations.rs`                  | `508-511`                                        | Delete the `typecheck::operator_interfaces::spec()` call (**Completed: 2026-10-29**—changed to use `state.probe().is_constraint(n)`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Reverse dependency       |
| 15  | `src/frontend/core/parser/statements/declarations.rs`                  | `472`                                            | Delete the `signature_params` argument—**Completed (2026-10-30)**: all construction sites deleted the field; in the same batch, the HashMap name table in the name-merging section was changed to positional alignment (the criterion being that pre-validation already guarantees element-for-element name identity)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Follows #4               |
| 16  | `src/frontend/core/parser/pratt/mod.rs`                                | `47`                                             | Delete the `Expr::FnDef` arm                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Follows #3 (completed)   |
| 17  | `src/frontend/core/parser/pratt/led.rs`                                | `466`                                            | Retain (the parameter-list retrieval point)—**“change to read Lambda directly as in 5.5” was not done**: this item was not in the 6.5.1 change list; its disposition is deferred with the declaration-driven checking mode in 6.8.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Retain                   |
| 18  | `src/frontend/core/types/mono.rs`                                      | `699-708`, `743-747`, `770-771`, `814`           | Delete 13 match arms (one for each deleted variant) (**Completed: 2026-10-29**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Follows #1               |
| 19  | `src/frontend/core/types/mono.rs`                                      | `620-642`                                        | Remove synonyms (case aliases, `i64`-family abbreviations, `"()"`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Consolidation            |
| 20  | `src/frontend/core/types/mono.rs`                                      | `627`                                            | Retain the `DateTime` alias (**Completed: S11.1 (issue #513)**—the alias was moved out, and the bare name reports E1003/E1002)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Retain                   |
| 21  | `src/frontend/core/types/lower.rs`                                     | New                                              | Move `From<Type> for MonoType` (currently at `mono.rs:692-830`) to the sole conversion point                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Addition                 |
| 22  | `src/frontend/core/lexer/state.rs`                                     | Keyword table                                    | Register `i64`/`int` and similar spellings as equivalent forms of `Int`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Consolidation            |
| 23  | `src/middle/core/ir.rs`                                                | Original `3` (currently `7` is a private `use`)  | Delete `pub use ... ast::Type` (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Pure deletion            |
| 24  | `src/middle/core/ir.rs`                                                | `678`                                            | Keep `FunctionCode.params` as `Vec<MonoType>` (already the case)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   | —                        |
| 25  | `src/middle/core/bytecode.rs`                                          | `814`, `816`                                     | Change `BytecodeFunction.params` / `return_type` to `MonoType` (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Consolidation            |
| 26  | `src/middle/core/bytecode.rs`                                          | `856`                                            | Change `BytecodeModule.type_table` to `Vec<MonoType>` (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Consolidation            |
| 27  | `src/middle/core/bytecode.rs`                                          | `2346`                                           | Change the `type_table` conversion to `.collect()` (the elements now have the same type)—the actual change was to **delete the conversion and copy the values unchanged** (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Follows #26              |
| 28  | `src/middle/core/bytecode.rs`                                          | Original `2352-2390` (**deleted**)               | **Delete** the entire `From<MonoType> for IrType` impl (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Pure deletion            |
| 29  | `src/backends/interpreter/image.rs`                                    | `44`                                             | Change `type_table` to `Vec<MonoType>` (**Completed: 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Consolidation            |
| 30  | `src/middle/passes/mono/function.rs`                                   | `358`-`623` (8 sites)                            | Handle the `AstType::AssocType` arms according to the gate's conclusion—**the conclusion has been decided and implemented: delete all 5 variants / 10 sites registered in 03 §2.2.2** (`Union`/`Option`/`Result`/`Sum`/`AssocType`, 2 each), rewriting both bridges (`substitute_type_ast` / `substitute_type_in_ast`) in the same batch                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Completed (2026-10-29)   |
| 31  | `src/frontend/core/lexer/state.rs` / `tools/type-tables/` / `build.rs` | New / after `build.rs:19-37`                     | Type-table gates T1/T2 (the original T3 was removed following the 2026-10-30 user decision)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Gate                     |
| 32  | `spawn/placement.rs`                                                   | `122`                                            | Delete the `Expr::FnDef` arm                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Follows #3               |
| 33  | `spawn/analysis.rs`                                                    | `912`                                            | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 34  | `formatter/handlers/expr.rs`                                           | `43`                                             | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 35  | `orchestrator.rs`                                                      | `1492`                                           | Same, obtaining the name from `Assign.target`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Follows #3               |
| 36  | `ir_gen.rs`                                                            | `4325`, `5097`                                   | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 37  | `typecheck/checker.rs`                                                 | `1642`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 38  | `typecheck/checker/semantic_tokens.rs`                                 | `1416`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 39  | `typecheck/inference/expressions.rs`                                   | `3374`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 40  | `typecheck/inference/existential.rs`                                   | `55`                                             | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 41  | `typecheck/passes/dead_code.rs`                                        | `305`                                            | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 42  | `typecheck/layers/ownership.rs`                                        | `1207`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Follows #3               |
| 43  | `typecheck/layers/termination.rs`                                      | `752`, `2303`                                    | Same + comment update                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Follows #3               |
| 44  | `parser/tests/ast.rs`                                                  | `837-847`                                        | Delete the `Expr::FnDef` test (**Completed: 2026-10-30**—the case was not deleted; it was rewritten as two Lambda-destructuring cases plus one end-to-end assertion)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Test                     |
| 45  | `typecheck/tests/checker.rs`                                           | `109-111`                                        | Rewrite as Lambda + Assign (**Completed: 2026-10-30**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Test                     |
| 46  | `types/tests/mono.rs`                                                  | `27-40`, `97`, `119-145`, `221`                  | Delete the lower assertions for the 11 dead variants                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Test                     |
| 47  | `src/middle/passes/mono/function.rs`                                   | `507-529`                                        | Delete the `AstType::Int`/`Float`/`Bool`/`Char`/`Void`/`String`/`Bytes` branches in `mono_to_ast_type`, uniformly using `AstType::Name` + `mono.type_name()`. **Must be processed in the same batch as #1**—**the metric has been corrected (completed: 2026-10-29)**: `mono.type_name()` is the lowercase internal name used for diagnostic display (`int64` / `void` / `string`); after 6.1.2 deletes the lowercase spellings, it becomes a `TypeRef` and **silently loses type identity**. The actual implementation therefore uses the new `MonoType::canonical_name()` (the strict inverse of `from_builtin_name`, with explicit width) + structural write-back (`Generic` / `Ref` / `Fn`)                                                                                                                                                                                                    | Consolidation            |
| 48  | `src/frontend/core/parser/ast.rs`                                      | `891`, `930`                                     | Add `probe: &dyn TypeEnvProbe` to the `extract_generic_param_names` signature; delete the `typecheck::operator_interfaces::spec()` call and use `probe.is_constraint(name)` instead. Callers (including `parser/tests/ast.rs`) pass `&NullProbe` (**Completed: 2026-10-29**—the implemented signature is at `ast.rs:927`; the 3 production callers in `ir_gen.rs` pass `SemanticProbe`, and the others pass `&NullProbe` / `&BuiltinProbe`)                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Reverse dependency       |
| 49  | `src/frontend/core/parser/statements/declarations.rs`                  | `42-80`                                          | Delete this file's `name_used_as_type` and call the merged implementation in `ast.rs`; change the `is_predicate` short-circuit to read `NameKind::Predicate` (**Completed: 2026-10-29**—the merged single implementation is at `ast.rs:848` and covers the leading check + predicate short-circuit + Struct/NamedStruct recursion)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Duplicate implementation |
| 50  | `src/frontend/core/parser/ast.rs`                                      | `912`                                            | Connect the `CONST_PARAM_TYPES` check through `NameKind::Builtin` (see 5.3) (**Completed: 2026-10-29**—dual-source wiring: `CONST_PARAM_TYPES.contains(name) && (kind_of == Builtin \|\| !knows_builtin_types())`; the fallback single-list criterion for a probe without the built-in name table is the pre-6.4 behavior)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Consolidation            |

> **The 6 implemented rows of 6.2 (#23 / #25 / #26 / #27 / #28 / #29)**: (completed on 2026-10-28)
> these 6 rows were completed in one batch—the four carriers were changed to carry `MonoType`
> (`bytecode.rs:814`, `:816`, `:856`; `image.rs:44`), the lossy bridge `From<MonoType> for IrType`
> and the `ir::Type` re-export alias were deleted, and decoding was changed to copy values unchanged
> (`bytecode.rs:2315`, `:2316`, `:2346`). **The line numbers in these rows have been re-anchored to
> the implemented state** (the original anchors `812` / `814` / `854` / `2339` / `2352-2390` were
> pre-change positions). See the task 6.2 commit message for measured figures and gate results.

> **The gate itself must also be gated**: `tools/type-tables`, like `code-tables`, requires `mod`
> declaration wiring (this repository has already experienced the consequences of 8 orphan test
> trees). When creating the crate, register it in the root `Cargo.toml` in the same batch.

### 6.4 Backward-Compatibility Strategy

**Constraint**: `tests/yaoxiang/` (293 single-file `.yx` corpus files) + the multi-file corpus layer
established in P2 (`tests/yaoxiang-multifile/`) + `src/std/tests/*.yx` + the standard library **must
all remain behaviorally unchanged** (identical diagnostic codes and messages; ordering may be
normalized).

| Risk                                                                | Assessment                                                                                                                                                                                                                                                                                                     | Mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| ------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source code contains type annotations such as `i64` / `int` / `f64` | After normalization to `Int`, `from_builtin_name` recognizes only canonical names                                                                                                                                                                                                                              | **Measured** (end of 5.3): 0 non-canonical names in actual type positions ⇒ 6.1.2 directly deletes the 22 spellings and **does not establish a lexer alias table**; the corpus diagnostic set remains unchanged                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| Source code contains `DateTime`                                     | The temporary compatibility alias was moved out of the built-in name table with S11.1 (issue #513) (the alias arm was deleted, and resolution is described at `mono.rs:1123` onward, with 15 names and no aliases); it is not a built-in name                                                                  | The window is closed: before the move, `DateTime` and `Int` were synonymous, with no behavior change; after the move, a bare `DateTime` annotation becomes a `TypeRef` and reports E1003/E1002 (a category-D semantic change approved by the user)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| `("()")` appears in type position                                   | It is not a product of the `Name` form; it is a spelling of `Void` (standard-library signature strings use `() -> Void`)                                                                                                                                                                                       | **Retain**: `()` shares an arm with `Void` and is one of the finalized 15 names                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `dump_bytecode` output changes                                      | The `type_table` element type changes from `ir::Type` to `MonoType`, producing a different `{:?}` format                                                                                                                                                                                                       | **Permitted by C3** (07 specifies that `dump_bytecode` is compared only in the C1/C2 phases). However, record the output diff in phase 2 for manual review                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |
| Behavior changes after the lossy bridge is fixed                    | See 6.2                                                                                                                                                                                                                                                                                                        | Corpus differential + targeted `dump_bytecode` comparison                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| The `mono_to_ast_type` rewrite changes type-substitution results    | `function.rs:507-529` is the exit point for monomorphized type substitution (`substitute_type_in_ast:532-537` converts the substituted `MonoType` back to `AstType`). After deleting variants, taking the `_` arm changes the result from `AstType::Int(64)` to something like `AstType::Name { name: "i64" }` | Targeted comparison in phase 3: select corpus files with generic substitution and compare the `type_name()` of the monomorphization products before and after the change. **Do not assume that `{:?}` output is equivalent.** **The metric has been corrected (measured in phase 3)**: equality must not use `type_name()`—it is the lowercase internal name used for diagnostic display, and comparing `type_name()` can show only that both are “int64,” not whether the canonical name is “Int64” or “i64.” Instead, compare **canonical-name round trips** (`from_builtin_name` ↔ `MonoType::canonical_name()` as mutual inverses for every name) + structural comparison of the write-back products. Measured: the dumps and `.42` product MD5 values of 4 generic-substitution programs are byte-for-byte identical to the pre-change values |
| `.yx` source itself                                                 | **Zero modifications**                                                                                                                                                                                                                                                                                         | This document does not require changes to any corpus or std source file. This is a hard acceptance criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |

**Hard acceptance conditions** (**2026-10-27 metric revision, carrying forward the 2026-10-26
decision ②**): `git diff --stat tests/yaoxiang tests/baselines src/std/` must be empty. **Directly
driven test files** under `tests/` may be modified when mechanically required by the change, but
each modification must be registered with **file / line count / rationale**, and **tests must not be
deleted or assertions weakened**. The original metric (`git diff --stat tests/ src/std/`) imposed a
blanket zero-difference requirement on all of `tests/`; this revision relaxes that by one level for
directly driven test files only. The zero-difference requirements for the corpus layer
(`tests/yaoxiang`), baseline layer (`tests/baselines`), and standard library (`src/std/`) remain
unchanged. **Exception**: the 6.8.2 behavior-fix batch is handled in a separate round and receives a
separate decision.

## Implementation Notes

The acceptance criterion uniformly uses 07's **C3: identical diagnostic codes and messages (ordering
may be normalized)**. The following is the phase breakdown for this track; the global cross-document
ordering is defined in RFC-039.

| Phase                                         | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Acceptance criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Rollback point                                                                                                                                                                                                                                                                                                                                                                                      |
| --------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0. Gates first**                            | Create `tools/type-tables` and implement T1/T2 (T3 initially landed in phase 0 and was later removed following the 2026-10-30 user decision). The first version of T1 **only reports and does not fail**. Take a full baseline over the **unmodified** code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | The T1 report accurately lists the 13 **parser-forward zero-construction** variants (including the characterization of `AssocType`: 0 forward / 2 AST→AST, disposition unchanged), and **separately lists the reverse-bridge reconstruction sites from 2.2 and the AST→AST reconstruction sites from 2.2.2**; 13 parser-forward zero-construction variants and 1 global zero-construction variant (`Enum` only) are reported separately; T2 is fully green or provides a repair list | No code changes; no rollback needed                                                                                                                                                                                                                                                                                                                                                                 |
| **1. Name normalization**                     | **Completed (2026-10-27)**: `from_builtin_name` (`mono.rs:839-886`) was consolidated to 15 names plus the temporary `DateTime` alias, deleting 22 in-implementation spellings; the 7 lowercase copies in `add_builtin_types`, the LSP list's `Uint` / `Int128`, and `sizeof`'s `Uint` arm were cleaned up in the same batch; **no lexer alias table was established** (corpus measurement found 0 non-canonical names). **Also verify whether `classify_generic_params` uses `signature_params` or `Lambda.params`** (**verified: it uses the unfiltered original signature list; after 6.5.2 it is provided by `Type::fn_params_flat`, see 5.6**)                                                                                                                                                                                                                                  | C3: the complete corpus diagnostic set is **identical item by item** to the phase 0 baseline                                                                                                                                                                                                                                                                                                                                                                                         | Separate commit; revertible                                                                                                                                                                                                                                                                                                                                                                         |
| **2. Bytecode type unification**              | **Completed (2026-10-28)**: four carriers changed to carry `MonoType`—`BytecodeFunction.params` (`bytecode.rs:814`) and `return_type` (`:816`), `BytecodeModule.type_table` (`:856`), and `Image.type_table` (`image.rs:44`); delete the lossy bridge `From<MonoType> for IrType` (formerly `bytecode.rs:2352-2390`) and the `ir::Type` re-export alias (the `pub use` line at the head of `ir.rs` was reduced to a private `use`; that private `use` was also subsequently removed); decoding now copies values unchanged (`bytecode.rs:2315`, `:2316`, `:2346`), so the prior silent information loss in which 8 classes of `MonoType` variant collapsed to `Void` no longer occurs                                                                                                                                                                                               | C3 + targeted `dump_bytecode` comparison (each row in the 6.2 table)—**measured fully green** (recorded in the task 6.2 commit message)                                                                                                                                                                                                                                                                                                                                              | Separate commit; revertible                                                                                                                                                                                                                                                                                                                                                                         |
| **3. Dead-variant deletion**                  | **Completed (2026-10-29)**: delete 13 variants per the 5.2 table (`ast::Type` 26 → 13); remove match arms such as `mono.rs:699-708` and the `types.rs:836` fallback (changed to a let-else that explicitly returns `Type::Name{"()"}`); **process `function.rs:507-529` (#47) and the 10 AST→AST sites (6.3.2) in the same batch**; update `types/tests/mono.rs`. **#47's metric has been corrected**: the original “uniformly use `AstType::Name` + `mono.type_name()`” is **invalid after 6.1**—`type_name()` is the lowercase internal name used for diagnostic display (`int64` / `void` / `string`), and after 6.1.2 deletes the lowercase spellings it becomes a `TypeRef` and **silently loses type identity**; the actual implementation uses the new `MonoType::canonical_name()` (the strict inverse of `from_builtin_name`, with explicit width) + structural write-back | C3 + fully green `cargo build` (exhaustive matches force every arm to be completed) + targeted generic-substitution comparison (last row of 6.4)—**measured fully green** (recorded in the task 6.3 commit message)                                                                                                                                                                                                                                                                  | Separate commit; revertible                                                                                                                                                                                                                                                                                                                                                                         |
| **4. Parser data flow**                       | **Completed (2026-10-29)**: add `probe.rs` (`TypeEnvProbe` + `NullProbe` + `BuiltinProbe` + `NameKind`); change `parser_state.rs` (add the `probe` field and `probe()` / `kind_of()` accessors, with **all 40 construction sites wired up** = 4 production + 36 test); delete the 2 parser-side `operator_interfaces::spec()` calls and change the 1 middle-side and 1 driver-side call to the narrow entry point `is_constraint_name` (#48); merge the two `name_used_as_type*` implementations into the single implementation at `ast.rs:848` (#49); connect `CONST_PARAM_TYPES` through `NameKind::Builtin` (#50). **Not done**: adding a `kind` field to `Type::Name` at `types.rs:162-165` (#10; fielding conflicts with this batch's C3 surface), and changing the `types.rs:836` fallback to an explicit error return (#12, moved to 6.5)                                    | C3 + **new assertion**: `grep 'typecheck' src/frontend/core/parser/` must return 0—**both greps measured 0 matches** (`typecheck` / `operator_interfaces`); 356/356 corpus files, zero drift across 216 IR snapshots, and `cargo test --all` exits 0 (lib 2868 → 2875 passed, +7)                                                                                                                                                                                                    | Separate commit; revertible                                                                                                                                                                                                                                                                                                                                                                         |
| **5. Dead AST variants and dedicated fields** | **Completed (merged into 6.8.1, 2026-10-30)**: delete `Expr::FnDef` (baseline measurement: **25 locations / 16 files** = 1 definition + 15 production consumers + 3 test constructions + 6 comments, of which 19 are code references); delete the parallel parameter tables in `Assign` / `TypeDefinition`; reshape `Type::Fn.params` into `Vec<Param>` (names and types co-located) → the single flattening entry point `Type::fn_params_flat`; retain `NamedParen` as a syntax node, with the binder explicitly interpreted by the type checker                                                                                                                                                                                                                                                                                                                                   | C3 + all **22 modules** in `tests/integration/` green (measured 22 `.rs` files; the original text's 18 was an old count); formatter parameter-position output remains byte-for-byte identical (all 355 `.yx` corpus files compared byte by byte); 356/356 corpus files, zero drift across 216 IR snapshots; `#[test]` count within `src/` 2878 → 2883 (no tests deleted)                                                                                                             | Split into 7 commits (2 deleting variants + 3 reshaping representations and deleting old representations + 2 fix rounds); **revert convention**: the variant-deletion commit can be reverted independently, while the test-migration commit must be reverted in tandem (see “Registration ①” in the task 6.5 commit message); see the task 6.5 commit message for measured figures and gate results |
| **6. Gate becomes strict**                    | **Completed (6.6.2, 2026-10-30 user decision 2A)**: T1 changed from warning to `panic!`, and **T1.6 reconnaissance-baseline reconciliation was connected to the same failure path** (a construction-site count differing from `SCOUT_BASELINE` fails immediately); according to decision 1A, `without_fn_param_names` was moved into the second category, returning the forward count to its frozen value; T4 was downgraded to a CI assertion                                                                                                                                                                                                                                                                                                                                                                                                                                      | `cargo build` **must fail** when a zero-construction variant is deliberately introduced; changing any `SCOUT_BASELINE` variant count by 1 **must also fail**—both mutations were measured using mechanically reversible patches (`scripts/dev/scratch.py trial`)                                                                                                                                                                                                                     | Separate commit                                                                                                                                                                                                                                                                                                                                                                                     |

**Dependency order**: 0 → 1 → 2 → 3 → 4 → 5 → 6. **Phases 3 and 5 must follow phase 2**—before phase
2 lands, the bytecode-side reverse bridge A (`From<MonoType> for IrType` in `bytecode.rs`) consumes
`IrType::String` / `IrType::Bytes`, so deleting the variants first would break compilation. That
bridge was deleted in 6.2.2; **the remaining rewrite surface when the variants are deleted in phase
3 is reverse bridge B** (`middle/passes/mono/function.rs`'s `mono_to_ast_type`, which still reverses
`String` / `Bytes` by name) and the three `ast::Type` carriers in `middle/core/ir.rs`. Phase 3's #47
must be processed in the same batch as #1; otherwise, `mono_to_ast_type` silently changes behavior.
**Phase 3 was completed on 2026-10-29**: reverse bridge B was changed to use `canonical_name` +
structural write-back; the three `ast::Type` carriers in `middle/core/ir.rs` **were not
changed**—6.3 only deleted variants and did not alter the IR shape (216 IR snapshots and 356 corpus
baseline lines had zero drift), and the carrier disposition **was actually completed in 6.6.11 /
6.6.12** (deleting the two zero-producer dead variants + replacing `TypeDecl` with an IR-native
narrowed carrier, so `ir.rs` no longer imports `ast`); the original “leave for phase 4” schedule was
not met, and this paragraph is authoritative.

**Downstream dependency**: [04-ssa.md](04-ssa.md) may begin only after all phases in this document
are complete. At that point, `BytecodeFunction.params`, `FunctionCode.params`, and `type_table` all
have the same element type, giving SSA type annotations a single destination.

### Mandatory Validation for Each Phase

| Phase | Required execution                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0     | `cargo run --manifest-path tools/type-tables/Cargo.toml -- --report`, manually verify the T1 report (**including the reverse-bridge reconstruction-site breakdown**)                                                                                                                                                                                                                                                                                                                                      |
| 1-5   | `cargo test`; full corpus differential over `tests/yaoxiang/` (07's third tier); item-by-item C3 comparison                                                                                                                                                                                                                                                                                                                                                                                               |
| 2     | Additionally: construct one `.yx` sample for each variant in the 6.2 table and compare `dump_bytecode` before and after the change                                                                                                                                                                                                                                                                                                                                                                        |
| 3     | Additionally: for corpus files with generic substitution, compare the monomorphization products before and after the change by `type_name()`—**the metric has been corrected (measured in phase 3)**: `type_name()` is the lowercase internal name used for diagnostic display and is insufficient for equality; instead compare **canonical-name round trips** (`from_builtin_name` ↔ `MonoType::canonical_name()` as mutual inverses for every name) + structural comparison of the write-back products |
| 4     | Additionally: `rg 'typecheck' src/frontend/core/parser/` returns 0                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 6     | Additionally: deliberately write a zero-construction variant and confirm that `cargo build` fails (red → green)                                                                                                                                                                                                                                                                                                                                                                                           |

## Key Decisions and Rationale

### Decisions

| Decision                     | Resolution                                                                                                                                                                                                                                                          | Rationale                                                                                                                                                                                                                                                                                      |
| ---------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Target representation shape  | `Type` as the sole type structure + `MonoType` as the working representation; delete the `ir::Type` alias                                                                                                                                                           | The `ir::Type` alias (the `pub use` line at the head of `ir.rs` before 6.2.2) directly caused the field types of `BytecodeFunction.params` and `FunctionCode.params` to differ (2.1). After the alias is deleted, both field types are unified and the `From` bridge loses its reason to exist |
| Reject “unify on `MonoType`” | Not adopted                                                                                                                                                                                                                                                         | This would create an L2→L3 reverse dependency (violating RFC-039's layering) and require adding `Span` / `ConstExpr` back to `MonoType`. See the complete argument in 5.1                                                                                                                      |
| Do not delete `NamedParen`   | Retain it as a pure syntax node and migrate binder semantics to the **type-check layer** (`src/frontend/core/typecheck/checker/refinement.rs:421`; `sema/` is the target directory name after the rename, while the repository's current directory is `typecheck/`) | `ast.rs:518-532` records that deletion would reintroduce an already-fixed correctness defect: `(r: P(m))` would silently substitute the undeclared `m` as a binder                                                                                                                             |
| Directory rename             | **Do it** (directory layering), executed at the end of P5/P6 as a pure move batch; paths in this document use the pre-rename current paths                                                                                                                          | 2026-10-03 decision (ChenXu233); 2026-10-04 supplement on implementation method                                                                                                                                                                                                                |

### Rejected Alternatives

None of the four alternatives was adopted: **retaining all three representations and adding only a
conversion layer** addresses none of the root causes, while `ir::Type` remains a non-independent
type and the dead variants, synonym table, and reverse dependency all remain; **using a macro to
generate the synonym table** treats the symptom rather than the cause—after `Type::Int(usize)` is
deleted, the macro has no reason to exist, and consistency should instead be guaranteed by gate T2
(more verifiable than macro expansion correctness); **deleting only dead variants without
unification** has the lowest cost but leaves the problem in place, with no gate preventing the next
person from adding `Type::Int128(usize)` and growing the same dead-variant problem (if only one
commit is possible, it should explicitly be recorded as a subset of this approach and include
delivery of the T1 gate); **unifying on `MonoType`** is discussed in 5.1.

### Benefits

- **Eliminate the maintenance burden at 19 locations**. `Expr::FnDef`'s 15 production consumers
  (including 3 exhaustive arms) + 3 test constructions + 1 variant definition form a parallel path
  that never executes; deleting it removes one branch each from `ir_gen.rs` / `ownership.rs` /
  `termination.rs`.
- **Eliminate one diverged duplicate implementation**. The two copies of `name_used_as_type` (2.4)
  had already diverged in recursion over definition-body fields; after merging, only one remains.
- **After the lossy bridge disappears, `IrType::Void` is no longer a “legal type value.”** This is
  the prerequisite for the “type consistency” invariant of 07's first validator layer to pass
  genuinely.
- **The gate makes regression impossible**. T1 turns “adding a zero-construction variant” from
  silently passing into a build failure—the existing `build.rs` mechanism in this repository proves
  that this approach works.
- **Zero source changes**. The 293 `.yx` corpus files and the std library require no modifications,
  which is the fundamental reason C3 can hold.

## Known Limitations and Risks

### Risks

- **Phase 2 may change behavior**. After the lossy bridge is fixed, the 8 `MonoType` variants can
  expose their real types rather than `Void`. The direction is a fix, but it changes paths that
  depend on signature bytecode. This is the document's largest uncertainty.
- **The characterization of `AssocType` depends on gate accuracy**. If T1 uses a line-level
  heuristic (counting `=>`) rather than `syn`, it may misclassify. This is why phase 0 requires
  manual verification.
- **If T1 undercounts reverse bridges, the disposition table and gate contradict each other**.
  Section 2.2 proves that 7 “dead variants” have production reconstruction sites in the reverse
  bridge. If T1 does not classify construction-site direction separately, those 7 are classified as
  having construction sites and exempted from deletion—the gate becomes an obstacle to the deletion
  work rather than a safeguard. | **2. Deleting `signature_params` carries semantic risk**
  (**verified and resolved: 6.5.2, 2026-10-30**). It carries the **unfiltered** parameter list,
  while `Lambda.params` is **filtered**. If `classify_generic_params` depends on the former, the
  change alters generic-classification results. **Measured conclusion**: `classify_generic_params` /
  `extract_generic_param_names` need the unfiltered list; flattening `Type::Fn.params` and the old
  `signature_params` come from the same source (the same `Param` nodes), so the classification
  results do not change. The proposal to use `Lambda.params` would change behavior and **was not
  adopted** (356/356 corpus files, 216 snapshots, and a fully green `cargo test --all`). | **3.
  Phase 3 touches `middle/passes/mono/function.rs`**. Besides the 8 `AssocType` matches,
  `mono_to_ast_type` at `507-529` is the exit point for monomorphized type substitution, and the
  rewritten substitution result's `type_name()` may change (last row of 6.4).
- **Non-canonical type names in the `.yx` corpus may not be zero**. If the corpus extensively uses
  type annotations such as `i64` / `int`, directly deleting synonyms in phase 1 is not viable, and
  the approach must degrade to “move them into a lexer alias table,” reducing the scope of
  `from_builtin_name`'s consolidation. (**Measured as 0**: the 6.0 survey in the end of 5.3
  therefore led to directly deleting the aliases rather than taking the alias-table route.)
- **The gate is initially red** (**this risk was handled in two steps**). If T1 launches directly
  with `panic!`, compilation is immediately blocked, so from 6.0.1 it first reports only and
  establishes the baseline; 6.6.2 then switches to `panic!`. By the time it became strict, the
  baseline had already been refreshed under the same metric to 13/13 consistent rows, and the
  current tree has 0 zero-construction variants.

## See Also

### Higher-Level and Same-Batch Documents

- [RFC-039 Compiler Feature Routing Directory Design (General Plan)](../../rfc/accepted/039-compiler-architecture.md)
  — higher-level general plan; four-layer model, criterion tiering, and the 3
  type-representation-related entries in route table C belong to this document
- [01-routing.md](01-routing.md) — Feature Routing Tables A/B/C, dependency-direction rules, and
  target directory structure
- [04-ssa.md](04-ssa.md) — SSA conversion; this document's prerequisite and downstream consumer
- [05-frontend-paradigm.md](05-frontend-paradigm.md) — Frontend paradigm; operator change-surface
  consolidation
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C3 category definition, diagnostic-set
  comparison specification, and the type-consistency invariant of the first IR validator layer

### Other RFCs

- [RFC-010 Unified Type Syntax](../../rfc/accepted/010-unified-type-syntax.md) — Basis for the
  unified `Type::Generic` path
- [RFC-011 Generic Type System](../../rfc/accepted/011-generic-type-system.md) — Generic mechanism
  and type-level constructors (`If` / `Match`); **does not carry a built-in type-name list**, so it
  is not a gate comparison target (the original T3 was removed following the 2026-10-30 user
  decision; see 5.7)
- [RFC-013 Error Code Specification](../../rfc/accepted/013-error-code-specification.md) — Example
  of a generation-time gate in `build.rs`
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — Origin of `Type::NamedParen` and `Type::ConstExpr`

### Code Locations

> **Line anchors were re-anchored to the 6.5 implemented state** (2026-10-30); entries deleted by
> earlier batches are retained and annotated with their deletion batch.

- `src/frontend/core/parser/ast.rs:441-541` — `ast::Type` definition (**13 variants** after the 6.3
  closeout; the 26-variant-era range was 427-541)
- `src/frontend/core/parser/ast.rs:518-532` — `Type::NamedParen` binder-semantics explanation
  (evidence that deletion would reintroduce the defect)
- `src/frontend/core/parser/ast.rs:778`, `:985` — `Param` (names and types co-located) and
  `Type::fn_params_flat` (the flattening entry point): the sole parameter representation after
  6.5.2/6.8.1
- (**Deleted**) `src/frontend/core/parser/ast.rs`'s `Type::without_fn_param_names`: a
  printing-boundary closure introduced in the 6.5 batch for “IR using `ast::Type` as its carrier”;
  after 6.6.12 replaced `FunctionBody::TypeDecl` with an IR-native narrowed carrier, AST no longer
  enters IR, the function lost its sole production call site, and it was deleted (T1's
  `REBUILD_FUNCTIONS` / `SCOUT_BASELINE_CALIBER` lost one entry in the same batch)
- `src/frontend/core/typecheck/probe.rs` — `CONST_PARAM_TYPES`: the sole authoritative list of
  **acceptable type names for const generic parameters** (formerly in `parser/ast.rs`, the third
  copy of L3 knowledge; after the parser's closed set was cleared, it moved back to L3, and the
  parser asks only through `TypeEnvProbe::is_const_param_type`; see 5.4)
- `src/frontend/core/parser/ast.rs:1097` — `name_used_as_type`: the single implementation after the
  6.4 merge (the former `name_used_as_type_in` and the copy in `declarations.rs` were merged)
- `src/frontend/core/parser/ast.rs:1178`, `:1275` — `extract_generic_param_names` and
  `classify_generic_params` (classified through the injected probe starting in 6.4)
- `src/frontend/core/parser/ast.rs:196-218`, `:222-228` — `ast::BinOp` / `ast::UnOp`
- `src/frontend/core/parser/statements/types.rs:162-165` — The parser represents every primitive
  type as `Type::Name`
- `src/frontend/core/parser/statements/types.rs:407-416` — `Result`/`Option` are not lowered into
  dedicated AST nodes
- `src/frontend/core/parser/statements/types.rs:823` — `extract_fn_type_info`: fallback for non-`Fn`
  forms (returns `Type::Name{"()"}` starting in 6.3; the `Type::Void` variant was deleted)
- (**Deleted, 6.4**) `src/frontend/core/parser/statements/declarations.rs:42-80` — the original
  `name_used_as_type`, merged into the single implementation in `ast.rs`
- `src/frontend/core/parser/statements/declarations.rs:441` — the hard-coded `"Terminates"` and the
  `typecheck::operator_interfaces::spec()` call (changed in 6.4 to use `ParserState::kind_of` / the
  injected probe; both literal references have disappeared, leaving only the comment here)
- `src/frontend/core/parser/pratt/nud.rs:512` — expression position is represented as an empty-body
  `Expr::Lambda`
- `src/frontend/core/parser/pratt/led.rs:431` — the `expr_to_params` arm retrieves the parameter
  list
- `src/frontend/core/types/mono.rs:1123` — the `from_builtin_name` built-in name resolution table
  (15 names, no aliases—`DateTime` was moved out with S11.1 (issue #513); finalized)
- `src/frontend/core/types/mono.rs:1216` — the `From<ast::Type> for MonoType` implementation (13
  match arms)
- `src/frontend/core/types/mono.rs:169` — the `MonoType` definition (approximately 22 variants)
- `src/frontend/core/types/const_data.rs:240`, `:327` — `const_data::BinOp` / `const_data::UnOp`
- `src/frontend/core/types/solver.rs:411` — `pub fn unify`
- `src/frontend/core/types/eval/const_eval.rs` — compile-time constant evaluation
- `src/frontend/core/types/eval/dependent_types.rs:478` — `check_structural_termination`
- (**Deleted, 6.2.2**) `src/middle/core/ir.rs:3` — evidence that `ir::Type` was an alias of
  `ast::Type`
- `src/middle/core/bytecode.rs:809` (`BytecodeFunction`), `:814` / `:816` (`params` / `return_type`,
  carrying `MonoType` since 6.2)
- (**Deleted, 6.2.2**) `src/middle/core/bytecode.rs:2352-2390` — the lossy
  `From<MonoType> for IrType` bridge
- `src/middle/passes/codegen/bytecode.rs:32`, `:275-278` — `BytecodeFile::type_table` and
  `FunctionCode`'s `Vec<MonoType>` field
- `src/middle/passes/mono/function.rs:458` — `mono_to_ast_type`: the reverse bridge rewritten in 6.3
  (using `canonical_name` + structural write-back)
- `src/backends/interpreter/image.rs:44` — the interpreter module's `type_table`
- `build.rs:33-51` — error-code registry generation-time gate (the model for the type-table gate)
- `build.rs:53-69` — RFC-013 code-table consistency comparison
- `tools/code-tables/Cargo.toml:15-16` — the gate crate depends only on `serde_json` (the root crate
  has no `syn`; introducing `syn` in `tools/type-tables` is the first exception)

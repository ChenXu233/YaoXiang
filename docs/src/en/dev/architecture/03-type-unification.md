# Unified Type Representation

> **Companion design document**. This article is a companion to
> [RFC-039 Compiler Architecture](../../rfc/accepted/039-compiler-architecture.md). The four-layer
> model, acceptance criterion tiers, and execution phase order are covered in the main RFC-039 text;
> the positioning of each companion document is covered in [this directory's index](index.md).

## Positioning and Scope

### Coverage

Converge the currently parallel type representations into a single representation, thereby
eliminating the four categories of burden derived from them:

- **13 `ast::Type` variants with zero construction in the parser-forward direction**
  (`ast.rs:427-541`, among the 26 variants; see 2.2; the “forward” definition excludes the reverse
  bridge and AST→AST reconstruction points)
- **A hand-written synonym table for type names** (`mono.rs:839-886`, see 2.3; WBS 6.1.2 has
  converged this into a 15-name resolution table)
- **The parser's genuine reverse dependency on the typechecking layer** (2 locations, see 2.4)
- **One expression variant, `Expr::FnDef`, with zero production construction** (**removed: WBS
  6.5.1, 2026-10-30**—the variant definition and every consuming arm were removed; see 2.6)

The concrete deliverables are four items: a per-variant disposition table for all 26 variants (5.2),
semantic classification of `Type::Name` through `NameKind` and elimination of the synonym table
(5.3), an injected `TypeEnvProbe` data flow (5.4), and build-time type-table gates T1/T2 (5.7; the
original T3 was removed by user ruling on 2026-10-30).

### Directory Renaming and This Document's Paths

RFC-039 decision D1 mandates renaming the execution directories (`typecheck/`→`sema/`,
`middle/core/`→`middle/ir/`), **to be completed together with P5/P6 rather than phased separately**.
The 50-item change list and every acceptance grep in this document are written against the **current
paths before the rename**—they form the construction baseline for each P6 batch **before the rename
batch**; the directory rename at the end of each batch is a **move-only batch** (C1 zero-diff) and
must be committed separately. The baseline becoming invalid after the rename commit is expected; use
git history as the bisection reference.

### Out of Scope

- **How to implement the directory rename**. `Type` is not moved out of `parser/ast.rs` in this
  phase; only `lower.rs` is added under `types/` as the sole conversion point. The directory rename
  (`typecheck/`→`sema/`, etc.) is performed at the end of P5/P6 as mandated by RFC-039 decision D1;
  its shape is described by the target directory structure in `01-routing.md`.
- **The four-layer model and dependency-direction rules**. See [01-routing.md](01-routing.md).
- **The tiering of equivalence criteria and validator implementation**. The definitions of C1-C6 and
  the three criterion tiers (IR validator / normalized snapshots / corpus differential testing) are
  covered in [07-equivalence-oracle.md](07-equivalence-oracle.md). This document cites only **C3
  (type-representation convergence)** as its acceptance criterion.
- **SSA conversion**. See [04-ssa.md](04-ssa.md). This document is its prerequisite, for the reasons
  given below.
- **The global P1-P10 execution sequence**. See the main RFC-039 text and
  [02-stage-contract.md](02-stage-contract.md). This document provides only the phase breakdown for
  its own workstream; see “Implementation Highlights.”

### Division of Labor with RFC-039

RFC-039 is the overarching blueprint: the four-layer model, criterion tiering, cross-document phase
order, and the rationale for performing this refactoring now. This document is the construction plan
for **the type-representation convergence workstream within RFC-039**: which variants to remove,
which files to change, in what order to make the changes, and which gates prevent regressions.

Every line number, variant list, and construction-site count in this document comes from static
verification of `src/`; each item provides its `file:line` evidence. **This document does not record
the execution process; it records code facts and the dispositions derived from them.**

For ease of cross-referencing with documents from the same batch, the “Target Design” and “Detailed
Design” chapters retain the `5.x` / `6.x` subsection numbering used elsewhere; all other chapters
follow this directory's standard structure.

### Why This Must Precede SSA Conversion

`ir::Type` is not a third independent type representation; it is a `pub use` alias of `ast::Type`
(the `pub use` line formerly at the head of `src/middle/core/ir.rs` before 6.2.2; that alias has
been removed, so it is no longer referenced by line number below). [04-ssa.md](04-ssa.md) is to
introduce register type annotations and new instructions into the IR. Without first converging the
representation, SSA type annotations would follow the `ir::Type` alias directly onto the syntactic
types of the 26 variants, effectively institutionalizing a third representation.

The current capability boundary of `ir::Type` is determined by two variants:

- `ast::Type::ConstExpr(Box<Expr>)` (`ast.rs:505`) embeds a complete expression tree inside a type.
  It is impossible for an IR instruction's type annotation to contain an `Expr`.
- `ast::Type::Literal { name, base_type }` (`ast.rs:475-481`) carries a source name and `Span`; it
  is the syntactic form of a compile-time literal type, not a runtime type.

Adding SSA type annotations on top of the 26 variants would permanently cement the 13 dead variants
and two syntax-only variants into the IR contract.

## Current State

Everything below is a statement of code fact, not a proposal. Each item provides `file:line`
evidence.

### 2.1 Three Parallel Representations and Lossy Bridging

> **Status note (2026-10-28, WBS 6.2 landed)**: this section records the state **before** 6.2
> landed. WBS 6.2 (6.2.1 / 6.2.2 / 6.2.3) changed all four type carriers to hold `MonoType`, removed
> the lossy bridge `From<MonoType> for IrType`, and removed the `ir::Type` re-export alias; every
> statement below concerning `ir::Type` or the lossy bridge is a **pre-change** fact, and locations
> marked “removed in 6.2.2” describe dispositions now in effect. Implementation details and measured
> figures are recorded in the commit message for task 6.2.

The multiplicity of type representations is the common upstream cause of four independent defects:

| Downstream symptom                                                             | Causal relationship to type representation                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| The same type text has multiple valid AST forms                                | Because `Type::Int(64)` (`src/frontend/core/parser/ast.rs:432`) and `Type::Name { name: "Int" }` (`ast.rs:428-431`) are **semantically equivalent but structurally different**, and the parser selects the latter, typechecking must add a table to translate the former back                                                                                    |
| Bytecode-layer signatures differ from IR-layer signatures                      | Because `ir::Type` is an alias rather than an independent type, `BytecodeFunction` (`src/middle/core/bytecode.rs:808`) can only obtain the alias; consequently, `params` is declared as `Vec<ir::Type>` (`bytecode.rs:812`), while `FunctionCode` (`src/middle/passes/codegen/bytecode.rs:275`) declares `params` as `Vec<MonoType>` (`codegen/bytecode.rs:277`) |
| Adding a builtin type name requires changes in multiple places, with no checks | Because the name→type mapping is scattered across `from_builtin_name` (`src/frontend/core/types/mono.rs:839-886`) and the string match in `bytecode.rs:2371-2376`; the mapping is duplicated in both places and the copies are never cross-checked                                                                                                               |
| `"Terminates"` is hardcoded in the parser                                      | Because the parser cannot determine “is this a type?” or “is this an operator interface?”, it can only embed type-layer knowledge in the syntactic layer as a string literal (`src/frontend/core/parser/statements/declarations.rs:496`)                                                                                                                         |

**The first three are representation problems; the fourth is a downstream side effect of a
representation problem.** Addressing only item 1 (removing dead variants) leaves the synonym table
and reverse dependency in place. Addressing only item 4 (injecting a callback into the parser) would
build on top of an inconsistent representation.

One of the three representations is an alias illusion:

| Name        | Definition location                                                        | Size        | Role                                                    |
| ----------- | -------------------------------------------------------------------------- | ----------- | ------------------------------------------------------- |
| `ast::Type` | `src/frontend/core/parser/ast.rs:427-541`                                  | 26 variants | Syntactic-layer type                                    |
| `MonoType`  | `src/frontend/core/types/mono.rs`                                          | 1,077 lines | Semantic-layer type (after monomorphization)            |
| `ir::Type`  | Before 6.2.2: head of `src/middle/core/ir.rs` (that line has been removed) | —           | **`pub use crate::frontend::core::parser::ast::Type;`** |

Before 6.2.2, the head of `ir.rs` first contained a `pub use … parser::ast::Type;` line, immediately
followed by a `use … typecheck::MonoType;` line. The IR module depended on two “type” symbols
simultaneously, even though one was merely an alias. (Both lines disappeared with removal of that
alias, so they are no longer referenced by line number.)

The serialization side has a fourth type carrier:

| Carrier                         | Element type    | Location                                   |
| ------------------------------- | --------------- | ------------------------------------------ |
| `BytecodeModule.type_table`     | `Vec<ir::Type>` | `src/middle/core/bytecode.rs:854`          |
| `FunctionCode.type_table`       | `Vec<MonoType>` | `src/middle/passes/codegen/bytecode.rs:32` |
| Interpreter module `type_table` | `Vec<ir::Type>` | `src/backends/interpreter/image.rs:44`     |

**Lossy bridging (pre-change fact; this impl was removed in 6.2.2).** `From<MonoType> for IrType`
(formerly at `src/middle/core/bytecode.rs:2353-2390`) degraded `MonoType` to `ast::Type`, with
**silent information loss**:

```rust
// bytecode.rs:2371-2376
MonoType::Generic { name, args } => match name.as_str() {
    "String" => IrType::String,
    "Bytes" => IrType::Bytes,
    "Tuple" => IrType::Tuple(...),
    _ => IrType::Void,          // ← Any other generic type silently becomes Void
},
// bytecode.rs:2378-2385
MonoType::Struct(_) | MonoType::Enum(_) | MonoType::Ref { .. }
    | MonoType::TypeVar(_) | MonoType::TypeRef(_) | MonoType::Union(_)
    | MonoType::Intersection(_) | MonoType::AssocType { .. } => IrType::Void,
```

All 8 `MonoType` variants collapsed into `IrType::Void`, in addition to the `_ => IrType::Void`
fallback (`bytecode.rs:2386-2387`; the comment itself admits this was a “transitional branch before
removing enum variants”).

Here, `IrType::Void` is a **valid type value rather than an error signal**. Downstream code
therefore cannot distinguish “this function genuinely returns `Void`” from “this function's return
type was lost during bridging”—one reason the “type consistency” invariant of 07's first-layer
validator cannot currently pass.

At the same time, `IrType::String` / `IrType::Bytes` point to `ast::Type::String` (`ast.rs:435`) and
`ast::Type::Bytes` (`ast.rs:436`), which are precisely the dead variants targeted by 2.2—**both ends
of the lossy bridge point to dead code**.

**Current state (since 6.2.2)**: the impl has been **removed entirely**, and decoding no longer
degrades and reconstructs `MonoType` as `ast::Type`—all four carriers now uniformly hold `MonoType`:
`BytecodeFunction.params` (`src/middle/core/bytecode.rs:814`) and `return_type` (same file, `:816`),
`BytecodeModule.type_table` (same file, `:856`), and `Image.type_table`
(`src/backends/interpreter/image.rs:44`); decoding now transfers the values unchanged
(`bytecode.rs:2315`, `:2316`, `:2346`). The collapse described above **no longer occurs**: those 8
`MonoType` variants retain their real types in signatures and type tables, and `IrType::Void` is no
longer used as a substitute for “lost information.” The `ir::Type` re-export alias (the
`pub use ... ast::Type` line formerly at the head of `src/middle/core/ir.rs` before 6.2.2) was also
reduced to a private import—the IR layer no longer publicly re-exports a syntactic-layer type. The
IR layer previously had three carriers that directly held `ast::Type`
(`Instruction::Cast.target_type` / `Instruction::TypeTest.ty` /
`FunctionBody::TypeDecl.definition`): the first two were removed under **WBS 6.6.11** together with
two **zero-producer** dead variants (their payloads were already discarded downstream); the last was
replaced under **WBS 6.6.12** with the IR-native narrowed carrier [`TypeDeclBody`] (field table
`Vec<TypeDeclField>` + bytecode type-table entry `self_type: MonoType`)—**the IR layer no longer
holds any `ast::Type`, and `src/middle/core/ir.rs` no longer imports the syntactic layer's `ast`**.
The bytecode-side `BytecodeInstr::Cast` of the same name is a **different construct** (its payload
is a type-table index `u16`, not a syntactic type) and remains unchanged.

### 2.2 Parser-Forward Zero-Construction Variants

**Definition used here**: the construction-site scan covers all of `src/`, excluding `tests/` and
`*/tests/*`. **Construction site = a `Type::<variant>` path in expression position** (positions in
patterns are excluded), with results divided into **three categories that must not be mixed**: ①
**parser-forward** (parser → AST); ② **AST→AST reconstruction** (the two replacement functions in
`middle/passes/mono/function.rs`); ③ **reverse bridge** (`From<MonoType> for IrType` and
`mono_to_ast_type`).

Of the 26 variants of `ast::Type`, the following 13 have **zero construction in the parser-forward
direction** (reconstruction points in the other two categories are covered in 2.2.1 / 2.2.2):

| Variant                              | Definition       | Parser-forward construction site                                                                                                                                                                                                                                                                         |
| ------------------------------------ | ---------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `Int(usize)`                         | `ast.rs:432`     | None (`mono.rs:699` is a match arm)                                                                                                                                                                                                                                                                      |
| `Float(usize)`                       | `ast.rs:433`     | None (`mono.rs:700` is a match arm)                                                                                                                                                                                                                                                                      |
| `Char`                               | `ast.rs:434`     | None (`mono.rs:701` is a match arm)                                                                                                                                                                                                                                                                      |
| `String`                             | `ast.rs:435`     | None (`mono.rs:702` is a match arm)                                                                                                                                                                                                                                                                      |
| `Bytes`                              | `ast.rs:436`     | None (`mono.rs:703` is a match arm)                                                                                                                                                                                                                                                                      |
| `Bool`                               | `ast.rs:437`     | None (`mono.rs:707` is a match arm)                                                                                                                                                                                                                                                                      |
| `Void`                               | `ast.rs:438`     | `types.rs:836` (**the only forward site = error fallback** `_ => (Vec::new(), Type::Void)`, registered as an itemized exemption; removed with 6.4 #12)                                                                                                                                                   |
| `Enum(Vec<String>)`                  | `ast.rs:449`     | None (`mono.rs:747` is a match arm)                                                                                                                                                                                                                                                                      |
| `Union(Vec<(String, Option<Type>)>)` | `ast.rs:448`     | None (`mono.rs:743` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                           |
| `Option(Box<Type>)`                  | `ast.rs:455`     | None (`mono.rs:770` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                           |
| `Result(Box<Type>, Box<Type>)`       | `ast.rs:456`     | None (`mono.rs:771` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                           |
| `Sum(Vec<Type>)`                     | `ast.rs:472`     | None (`mono.rs:814` is a match arm); 2 AST→AST reconstruction sites, see 2.2.2                                                                                                                                                                                                                           |
| `AssocType { .. }`                   | `ast.rs:463-471` | None (`mono.rs:781-786`, `formatter/handlers/types.rs:84`, and `semantic_tokens.rs:230` are match arms); **2 AST→AST production reconstruction sites**: `function.rs:456` (`substitute_type_ast`) and `function.rs:623` (`substitute_type_in_ast`), rewritten in the same batch as 6.3; **D8 unchanged** |

> **Definition-column line-anchor drift registry (P6 6.0 measurement, 2026-10-27)**: the
> “Definition” columns in this table and in the 5.2 table were written on 2026-10-05. Since then, 17
> lines were inserted before the `ast::Type` enum (`pub enum Type` moved from 427 to 444), so the
> definitions of **all 26 variants shifted uniformly by +17** (for example, `Int` moved from 432 →
> 449 and `NamedParen` from 533-540 → 550-557). This round only **records** that drift and does not
> alter the table body; all subsequent references use the `ast::Type` symbol as the anchor.

The root-cause chain can be fully verified:

1. **The parser represents all primitive types as `Type::Name { name }`**—the fallback arm at
   `src/frontend/core/parser/statements/types.rs:162-165` directly returns
   `Some(Type::Name { name, span: name_span })`.
2. **`Result` / `Option` are not lowered into dedicated nodes**—the comment at `types.rs:392-396`
   states explicitly: “RFC-010: Result/Option are not lowered into dedicated AST nodes… They follow
   the same `Type::Generic` path as user-defined generic types. The type representation remains
   `Generic{"Result"/"Option", args}`.”
3. **The only forward construction site of `Type::Void` is an error
   fallback**—`_ => (Vec::new(), Type::Void)` at `types.rs:836`, at the end of a match returning
   `(Vec<Param>, Type)`.

`NamedStruct` (`ast.rs:443-447`), `Literal` (`ast.rs:476-482`), and `MetaType` (`ast.rs:497-504`)
have production construction sites: `types.rs:364`, `types.rs:571`, `types.rs:100`, and
`declarations.rs:573`, respectively. They are not dead variants.

**These 13 variants have construction sites in test code**
(`src/frontend/core/types/tests/mono.rs:27-40`, `97`, `119-145`, `221`;
`src/frontend/core/typecheck/inference/tests/statements.rs:81`, `366`, `525`, `567`, `591`, `620`).
Therefore, the statement in this document is “**zero construction in the parser-forward
direction**”: it means neither “zero references globally” nor “zero production construction”—11 of
them do have production construction points in the other two categories (reverse bridge / AST→AST
reconstruction). These tests themselves codify the behavior under test: they assert exactly what
these syntactic forms lower to as `MonoType`, even though the parser never produces them. When the
variants are removed, these tests must be removed or rewritten as well.

#### 2.2.1 Definition Boundary (1): The Reverse Bridge Reconstructs Seven of Them

The “zero forward construction” designation in the table above holds only in the **parser → AST
forward-construction** direction. In the reverse direction, there are two production-level
`MonoType → ast::Type` reconstructions that **actually construct seven variants from the table
above**:

| Reverse bridge                                                   | Location                                 | Members of the 13 variants reconstructed                                                                                 |
| ---------------------------------------------------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------------------ |
| `From<MonoType> for IrType`                                      | `bytecode.rs:2353-2390`                  | `Int` (`2357`), `Float` (`2358`), `Bool` (`2359`), `Char` (`2360`), `Void` (`2361`), `String` (`2372`), `Bytes` (`2373`) |
| `mono_to_ast_type` (nested `fn` inside `substitute_type_in_ast`) | `middle/passes/mono/function.rs:507-529` | `Int` (`512`), `Float` (`513`), `Bool` (`514`), `Char` (`515`), `Void` (`516`), `String` (`522`), `Bytes` (`523`)        |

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

**This definition boundary directly affects the disposition**:

- The `bytecode.rs` location disappears together with 6.3's #28 (removal of the entire
  `From<MonoType> for IrType` impl), so it creates no additional cost.
- `function.rs:507-529` **is not covered by any existing change item**. It is a `MonoType → AstType`
  type-name inverse resolver (annotated `#299` in the comment), converting `String` / `Bytes` from
  `Generic` back into their dedicated variants by name. After removing `ast::Type::String` /
  `Bytes`, these two guard branches must be rewritten; after removing `Int` / `Float` / `Bool` /
  `Char` / `Void`, the behavior of the `_` arm changes (some types that previously fell into `_`
  silently switch to `AstType::Name`). This is item 47 added to 6.3.
- **Direct consequence for the gates**: a T1 gate that scans only forward construction sites would
  classify the seven variants above as having construction sites and thus exclude them from the
  removable list. T1 must explicitly include the reverse bridge in its counting scope; otherwise its
  conclusions contradict this document's disposition table (see 5.7).

#### 2.2.2 Definition Boundary (2): AST→AST Reconstruction (the Third Category Added in This Revision)

`substitute_type_ast` (320-497) and `substitute_type_in_ast` (499-655) in
`middle/passes/mono/function.rs` are **AST→AST** type-variable substitutions (they recreate an
existing AST type; they are **not** `MonoType → AST` conversions). P6 T1 gate measurement (6.0.2
baseline, 2026-10-27): **15 variants / 28 sites**, of which **5 variants / 10 sites** belong to the
13-name list above:

| Variant     | AST→AST reconstruction sites |
| ----------- | ---------------------------- |
| `Union`     | `377`, `606`                 |
| `Option`    | `427`, `600`                 |
| `Result`    | `431`, `602`                 |
| `Sum`       | `467`, `632`                 |
| `AssocType` | `456`, `623`                 |

**When 6.3 removes these five variants, it must rewrite all 10 sites in the same batch**; otherwise,
the corresponding arms fail to compile after the variants are removed. **Implemented (WBS 6.3.2,
2026-10-29)**: all 10 sites were removed; see the commit message for task 6.3 for the disposition
table.

### 2.3 Hand-Written Synonym Table

`MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs`; measured at 841-867 / **13 arms**
when this section was drafted; after WBS 6.1.2, **839-886 / 15 arms / 16 spellings**) uses a string
table to map type names to `MonoType`:

```
"Int" | "int" | "Int64" | "int64" | "i64"  => Some(MonoType::Int(64)),   // :843
"DateTime" | "datetime"                     => Some(MonoType::Int(64)),   // :850
"Int32" | "int32" | "i32"                   => Some(MonoType::Int(32)),   // :851
...
"Void" | "void" | "()"                      => Some(MonoType::Void),      // :863
```

**The sole reason this table exists is to bridge the inconsistency in the AST layer**: because
`Type::Int(64)` and `Type::Name { name: "Int" }` are semantically equivalent but structurally
different in the AST layer (and the parser produces only the latter), `from_builtin_name` must
accept capitalization variants, abbreviations, signed names, and the `DateTime` alias. The presence
of `"()"` on the `Void` line is especially revealing: it cooperates with the `Type::Void` fallback
at `types.rs:836`.

The same knowledge of “which names are builtin type names” exists in seven copies throughout the
repository, with no consistency checks among them:

| #   | Location (**measured 2026-10-27**; this section was drafted on 2026-10-05, so the original line numbers have drifted)             | Form                                                                                                                                                                                                                              |
| --- | --------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs`, measured 839-886 / **15 arms / 16 spellings**; after WBS 6.1.2) | String match, name → `MonoType`                                                                                                                                                                                                   |
| 2   | `src/middle/core/bytecode.rs:2371-2376`                                                                                           | String match, copying `"String"` / `"Bytes"` / `"Tuple"`                                                                                                                                                                          |
| 3   | `CONST_PARAM_TYPES` (`src/frontend/core/parser/ast.rs`, measured 855-858)                                                         | A `&[&str]` constant containing 15 const generic parameter names (`"Int"` / `"Bool"` / `"Float"` / `"I8"`…`"F64"` / `"Char"` / `"String"`)                                                                                        |
| 4   | `src/lsp/world.rs:182`                                                                                                            | The LSP-side list of builtin type names (14 names = the 15 names without `()`; WBS 6.1.2)                                                                                                                                         |
| 5   | `ConstKind::from_ast_type_name` (`src/frontend/core/types/const_data.rs`, measured 407)                                           | String match, name → `ConstKind`. **Its coverage differs from item 1**: it does not accept lowercase or the `i64` / `i32` family of aliases (registered by the P0 gate on 2026-10-06)                                             |
| 6   | The base-type size table in `eval_builtin` (`src/frontend/core/types/eval/const_eval.rs`, measured 497-512)                       | String match, name → byte size. It previously contained a `"Uint"` arm (item 1 has no `Uint` mapping)—WBS 6.1.2 removed that arm, and `sizeof(Uint)` now reports an unknown type. **Dead arm and living evidence of table drift** |
| 7   | `to_type_id` (`src/middle/passes/codegen/bytecode.rs`, measured 735-775; `"Set" => 25` at 762)                                    | String match, builtin name → serialized type ID. `"Set" => 25` contradicts the typechecking side's “Set except by name” rule (`inference/expressions.rs:2917-2918`, decision 4 of #300)                                           |

> **Line-anchor drift registry (P6 6.0 measurement, 2026-10-27)**: the **line numbers of all seven
> copies in this section have drifted** (item 1 by +223 lines and the others by 2–9 lines each), but
> **the number of entries and their contents have not changed** (item 1 had 13 arms when this
> section was drafted, item 3 has 15 entries, and item 4 had 15 entries when drafted; after WBS
> 6.1.2, item 1 has 15 arms / 16 spellings and item 4 has 14 entries). All subsequent references use
> the **symbol anchor + repository path**; the line numbers in this table are for location only. The
> arm counts of item 1 and the living drift evidence in items 5 / 6 / 7 (the dead `Uint` arm and the
> contradiction between `Set` and the typechecking side) **all remain**, and this section made no
> code changes.

`CONST_PARAM_TYPES` in item 3 is used by `extract_generic_param_names`
(`src/frontend/core/parser/ast.rs`, measured 932) to identify const generic parameters. It
enumerates “type names usable as const parameters” and **partially overlaps with, but is not
identical to,** the full set handled by `from_builtin_name`; no mechanism keeps the two
synchronized. Item 4 is the LSP's fourth copy of syntax-highlighting and hover knowledge, likewise
without validation (T2's comparison scope includes it).

Items 5-7 were registered by the initial run of `check-concepts.py` on 2026-10-06: item 5 is a
second type-name synonym table; items 6 and 7 share the same root cause with items 1-4 (string-keyed
tables mapping builtin names to semantics / IDs), although their purposes differ and they drift with
the same risk. That same gate run also found 11 string dispatches of builtin container names on the
typecheck / eval / middle sides (`"List" | "Vec" | "Array"` ×4, `"String" | "Bytes"` ×4, etc.).
**These are outside both this section and the parser data-flow coverage of 5.4**; the inventory and
disposition are recorded in [06-cleanup-inventory.md](06-cleanup-inventory.md) §G3 as P6
expanded-verification items.

### 2.4 The Parser's Reverse Dependency on the Type Layer

RFC-039 routing table C records three entries (`declarations.rs:27-80` calls
`is_type_param_annotation` / `name_used_as_type`; both functions belong to the type layer).
**Measurement differs from that description**: these two functions are defined inside the parser
itself, not in the type layer.

- `is_type_param_annotation` is defined at
  `src/frontend/core/parser/statements/declarations.rs:27-33` (the repository's only `fn`
  definition)
- `name_used_as_type` is defined at `declarations.rs:42-80` (the repository's only `fn` definition)
- `declare_predicate` / `is_predicate_name` are defined at
  `src/frontend/core/parser/parser_state.rs:46` / `54`, also inside the parser

There are exactly **2 production locations** that genuinely reference `typecheck` across layers, and
both call the same function, `crate::frontend::core::typecheck::operator_interfaces::spec`:

| #   | Location                                                  | Enclosing function                    | Purpose                                                                                      |
| --- | --------------------------------------------------------- | ------------------------------------- | -------------------------------------------------------------------------------------------- |
| 1   | `src/frontend/core/parser/statements/declarations.rs:509` | Signature-parameter filtering closure | Determines constraint-position parameters (`T: Add`), which do not occupy runtime parameters |
| 2   | `src/frontend/core/parser/ast.rs:930`                     | `extract_generic_param_names`         | Determines constraint-position parameters and produces `GenericParamName` with `constraints` |

The second location is deeper—**`parser/ast.rs` itself** (the entire block at `ast.rs:847-948`,
alongside `StmtKind` / `Expr` in the same file) directly references a typecheck symbol. Routing
table C records only the `declarations.rs` location.

It and the hardcoding at `declarations.rs:498-499` jointly form the same decision:

```rust
// declarations.rs:498-499
// Extended as builtin predicates are added (the future open-set solution:
// pass predicate names down to the parser, or change them into a form the
// syntactic layer can determine). The parser does not hold a type environment,
// so it checks two things: hardcoded builtin predicates and declarations
// already parsed in this pass (`declare_predicate`).
let is_predicate_app =
    |n: &str| n == "Terminates" || state.is_predicate_name(n);
```

The comment admits that this is a temporary form of the “future open-set solution.”
`n == "Terminates"` **embeds type-layer knowledge in the syntactic layer as a string literal**.

**Why this is downstream of the type-representation problem**: the parser needs to ask “is this an
operator interface name?” because it must distinguish whether `Type::Name` denotes a type or an
interface constraint. **`Type::Name { name: String }` uses an undifferentiated string to carry at
least four meanings** (concrete type / type variable / constraint name / predicate name). The
syntactic layer cannot determine this on its own, so the decision is forced up into the type layer.

#### Duplicate Implementation: Same Name and Meaning, but Behavior Has Diverged

There are two implementations of `name_used_as_type`. The comment at `ast.rs:843-846` acknowledges
this:

```rust
/// Whether a parameter name is treated as a type reference in the given type
/// (`(N: Int) -> (n: N)`'s `N`).
///
/// This is synonymous with `name_used_as_type` in `declarations.rs`; it is
/// implemented independently here to avoid a cross-module dependency within
/// the parser.
pub fn name_used_as_type_in(   // ast.rs:847
```

The two implementations **have already diverged**:

| Dimension               | `declarations.rs:42-80` `name_used_as_type`                                     | `ast.rs:847-885` `name_used_as_type_in`              |
| ----------------------- | ------------------------------------------------------------------------------- | ---------------------------------------------------- |
| Signature               | Takes an `is_predicate: &dyn Fn(&str) -> bool` callback                         | Takes no callback                                    |
| `Type::Generic` branch  | First short-circuits on `is_predicate(app_name)` and returns `false` (`:54-56`) | No such short-circuit; directly recurses into `args` |
| `Type::Struct { body }` | **Absent** (falls into `_ => false`)                                            | **Present** (`:871-879`, traverses `Field` / `Expr`) |
| `Type::NamedStruct`     | **Absent**                                                                      | **Present** (`:880-882`, traverses `fields`)         |

The comment at `ast.rs:868-870` records the origin of the latter two branches: “These two branches
were previously missing. When const generic parameters were referenced inside a definition body,
‘used as a type’ could not be determined, and annotation validation incorrectly reported a legal
const parameter as an unknown name.”

In other words: **the function was duplicated to avoid a cross-module dependency, but its fixes did
not flow back into the original.** The `ast.rs` version recursively handles fields inside definition
bodies, while the `declarations.rs` version does not—the same source text produces different results
at the two decision points. This duplicate must be merged when 5.3 introduces `NameKind`.

### 2.5 Parallel Operator Enums

There are two operator enums, neither referencing the other, and **their members have already
diverged**:

| Concept         | Syntactic layer                 | Constant-evaluation layer                                             | Difference                                                                                                                                     |
| --------------- | ------------------------------- | --------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------- |
| Binary operator | `ast::BinOp` (`ast.rs:191-213`) | `const_data::BinOp` (`src/frontend/core/types/const_data.rs:234-258`) | The syntactic layer alone has `Neq` (`:197`), `Range` (`:205`), and `Assign` (`:206`); the constant layer uses `Ne` (`:243`) rather than `Neq` |
| Unary operator  | `ast::UnOp` (`ast.rs:217-223`)  | `const_data::UnOp` (`const_data.rs:321-330`)                          | The syntactic layer alone has `Deref` (`:222`); the constant layer alone has `BitNot` (`:329`)                                                 |

Each also independently implements a complete `Display` (`const_data.rs:291-317`) and classification
predicates (`const_data.rs:260-289`: `is_arithmetic` / `is_comparison` / `is_logical` /
`is_bitwise`).

**Why this is part of the type-representation problem**: `ast::BinOp::Assign` (`ast.rs:206`) and
`ast::UnOp::Deref` (`ast.rs:222`) **are not types**—when they appear in type position, they fall
into `Type::ConstExpr` (`ast.rs:506`), the “compile-time-only variant.” This is directly related to
the IR-layer type discipline in 6.1: after convergence, `Type::ConstExpr` disappears once
`Type → MonoType` has been applied and is never visible to the IR, whereas `Assign` / `Deref`
continue to exist through paths such as `ir_gen.rs`'s `BinOp::Assign => Ok(MonoType::Void)`
(`inference/expressions.rs:875`). Because the two enums have diverged, neither side can determine on
its own which operators may appear in type position.

This phase does not merge the two enums (their ownership is covered under “change surface for
operators” in [05-frontend-paradigm.md](05-frontend-paradigm.md)), but the T1 gate's scan scope
should include `ast::BinOp` / `ast::UnOp`, so that “new zero-construction operator” is equally
visible.

### 2.6 `Expr::FnDef`: An Expression Variant with Zero Production Construction (Removed: WBS 6.5.1, 2026-10-30)

**This section records facts after implementation**: `Expr::FnDef` was formerly a variant of
`ast::Expr`. It was indeed **zero-construction in production**—the repository contained only two
construction sites (`src/frontend/core/parser/tests/ast.rs` and
`src/frontend/core/typecheck/tests/checker.rs`), both in tests.

However, **there were far more than 4 consumption sites**: the baseline measured **15 production
consumption sites** (classified in 5.5), plus 6 comments mentioning the variant. In the final 6.4
state, `git grep -n "FnDef" -- src/` measured **25 lines / 16 files** = 1 definition + 15 production
consumption sites + 3 test construction sites + 6 comments.

**The path actually taken by function definitions** is: `pratt/nud.rs` constructs `Expr::Lambda`,
and `parser/statements/declarations.rs` constructs `StmtKind::Assign` (placing the `Lambda` in
`value`). In other words, the `FnDef` branch was **a never-executed parallel path maintained by 19
code locations** (15 consumption sites + 3 test construction sites + 1 definition).

**Final state**: the variant definition and every consuming arm were **removed completely**;
`git grep -n "Expr::FnDef" -- src/` within `src/` returns 0 matches (the bare word `FnDef` remains
only in 2 explanatory comments). See the commit message for task 6.5 for the per-site disposition
table, test migration, and measured figures; see 5.5 for the design of the merge.

### 2.7 Syntactic Nodes Storing Semantics on Behalf of the Type Layer

**First, `StmtKind::Assign` formerly carried a typechecker-specific field (fixed: WBS 6.5.2 + 6.8.1,
2026-10-30).** Before 6.5.2, the `Assign` variant contained `signature_params: Vec<Param>` (formerly
`ast.rs:244-245`), and its comment stated explicitly: “The first group of parameters in the
signature is preserved verbatim (including parameter names) for typechecker use in
`classify_generic_params`”—the statement AST reserved a dedicated slot for the typechecker.

The current representation keeps parameter names and types **together** in the type annotation's
`Type::Fn.params` (`Vec<Param>`), whose sole access point is `Type::fn_params_flat` (`ast.rs:985`).
`Assign` no longer stores a separate parameter table; `TypeDefinition` now carries the declaration
signature `type_annotation: Option<Type>` (the same carrier as `Assign`).

**Second, expression position is treated as a parameter list.** `(a: Int, b: Int)` is parsed at
`src/frontend/core/parser/pratt/nud.rs:505-514` as
**`Expr::Lambda { params, body: Box::new(Block { stmts: Vec::new(), .. }) }`**—a **Lambda with an
empty body**. The `Expr::Lambda { params, .. } => Some(params.clone())` arm at
`src/frontend/core/parser/pratt/led.rs:466` then “fishes it back out” and uses it as a parameter
list.

In other words, a normal AST variant is used as a **temporary parameter-list carrier**, and another
module's match arm restores its meaning.

**Third, `Type::NamedParen` carries the return-position binder name.** The comment at
`ast.rs:518-532` states explicitly:

> RFC-027 §3's return-position refinement relies on it to declare the **return formal parameter
> name** (called a binder here)… **Without it, the typechecker can only guess** that “a free
> variable outside scope in a constraint is the return-value formal parameter,” so `(r: P(m))`
> silently substitutes the undeclared `m` as well (observed defect).

A syntactic node is storing binder identity on behalf of the type layer.

## Target Design

### 5.1 Shape of the Target Representation

**Proposal: a single representation = `Type` (formerly `ast::Type`) as the sole type structure;
`MonoType` is demoted to the typechecker's internal working representation; the `ir::Type` alias is
removed.**

The three representations converge into **two roles**, but only one is a “type”:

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

**Why not “merge everything into `MonoType`”** (this is the most likely proposal and is rejected
here):

1. `Type` carries `Span` (`ast.rs:430`, `458`, `464`, `478`, `499`, `490`, `533-540`, etc.), whereas
   `MonoType` does not. C3 in 07 requires identical diagnostic codes and messages—diagnostic
   position information must remain traceable to source. Adding `Span` to `MonoType` would force
   monomorphized types to carry a collection of meaningless sentinel spans.
2. `MonoType` contains `TypeVar` and substitution states (`types/substitute.rs:112`, `pub fn unify`
   at `types/solver.rs:411`). These are **intermediate states of the typechecker's solving
   process**, not types themselves. Putting them into the sole type structure would require the IR
   construction layer to understand type variables.
3. `ast::Type::ConstExpr(Box<Expr>)` (`ast.rs:506`) and `ast::Type::Literal` (`ast.rs:476-482`) are
   **compile-time** concepts (RFC-027) and are lowered away in `MonoType`. Unifying on `MonoType`
   would require adding these syntactic forms back to it.
4. **The decisive reverse argument**: elevating `MonoType` to the sole representation would make the
   L2 syntactic layer depend on types from the L3 semantic layer. RFC-039 explicitly prohibits L2
   from depending on L3. Eliminating reverse dependencies is one of this document's goals, so
   choosing a solution that creates one would be self-contradictory.

**Why `ir::Type` must be deleted rather than “retained”**:

The `ir::Type` alias (the `pub use` line formerly at the head of `ir.rs` before 6.2.2) made
`BytecodeFunction.params` (`bytecode.rs:812`) and `return_type` (`bytecode.rs:814`) use `ir::Type`,
whereas the serialization side uses `MonoType` in `codegen/bytecode.rs:277-278`. The two field types
were connected by `file.type_table.into_iter().map(|t| t.into())` at `bytecode.rs:2339` and the
lossy `From` bridge at `bytecode.rs:2353-2390`.

**The sole reason the `From` bridge exists is that “the two sides use different field types.”** Once
`bytecode.rs:812`, `bytecode.rs:814`, `bytecode.rs:854`, and `image.rs:44` are uniformly changed to
`MonoType`, `From<MonoType> for IrType` loses its reason for existing and can be removed in its
entirety, eliminating the reverse reconstruction recorded in 2.2.

**Explicitly out of scope**: moving `Type` from `parser/ast.rs` to `sema/types/`. This phase only
adds `lower.rs` under `types/` as the sole conversion point and leaves the definition of `Type` in
place. The directory rename is performed at the end of P6 as an independent move-only batch under
D1—afterward, `Type` belongs at the top-level `ast/type_.rs` (the AST top-level domain), while
`sema/types/` is the home of the `MonoType` working representation.

### 5.2 Per-Variant Disposition Table for All 26 Variants

> **Implemented (WBS 6.3, 2026-10-29)**: all 13 “remove” items in this table **have been
> implemented**—`ast::Type` converged from 26 variants to 13 variants (13 removed, 1 migrated, 12
> retained); both type bridges (reverse bridge B, `mono_to_ast_type`, and the two AST→AST
> substitutions) were rewritten in the same batch. See the commit message for task 6.3 for measured
> figures, the 10-site disposition table, and the acceptance criteria.

> Disposition categories: **remove** (zero construction in the parser-forward direction), **retain**
> (has forward construction), **migrate** (semantics move to another node).

> **Line-number convention**: the “Definition line” column gives each variant's **original location
> before removal** (the 26-variant era; 6.3 removed 13 of them); the line numbers of matching sites
> in the “Rationale” column use the same **pre-6.3 baseline** and are not updated as the code
> shifts. This batch only refreshes the definition lines of variants that still exist (rows 14
> and 26) and corrects the now-invalid consumption site in row 14.

| #   | Variant                                                            | Definition line  | Disposition                                | Rationale                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| --- | ------------------------------------------------------------------ | ---------------- | ------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | `Name { name, span }`                                              | `ast.rs:428-431` | **Retain** (strengthen)                    | The parser's **sole** output path for primitive types (`types.rs:162-165`). After the 12 primitive type variants are removed, all primitive types use it. A “semantic kind of name” annotation must be added; see 5.3                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 2   | `Int(usize)`                                                       | `ast.rs:432`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:699` is a match arm). The bit width is carried by the `Name` path through `from_builtin_name`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| 3   | `Float(usize)`                                                     | `ast.rs:433`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:700` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 4   | `Char`                                                             | `ast.rs:434`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:701` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 5   | `String`                                                           | `ast.rs:435`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:702` is a match arm). **Note**: `IrType::String` at `bytecode.rs:2372` consumes it; that arm must be rewritten after removal                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| 6   | `Bytes`                                                            | `ast.rs:436`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:703-706` are match arms). As above, `bytecode.rs:2373` consumes it                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 7   | `Bool`                                                             | `ast.rs:437`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:707` is a match arm)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 8   | `Void`                                                             | `ast.rs:438`     | **Remove**                                 | The sole forward construction site is the error fallback `types.rs:836` (`_ => (Vec::new(), Type::Void)`, registered as an itemized exemption). That fallback is removed together with 6.4's error-path refactoring                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 9   | `Struct { body }`                                                  | `ast.rs:439-442` | **Retain**                                 | Has production consumers (`mono.rs:709`, `checker.rs:3167`, etc.)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 10  | `NamedStruct { name, name_span, fields }`                          | `ast.rs:443-447` | **Retain**                                 | Has production construction site `types.rs:364`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 11  | `Union(Vec<(String, Option<Type>)>)`                               | `ast.rs:448`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:743-746` are match arms); 2 AST→AST reconstruction sites (`function.rs:377`/`606`) rewritten in the same batch as 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 12  | `Enum(Vec<String>)`                                                | `ast.rs:449`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:747` is a match arm); zero across all three categories (the only globally zero-construction variant). Enums use `Struct` + `TypeBodyItem`; this is unrelated to `MonoType::Enum(_) => IrType::Void` at `mono.rs:2378`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 13  | `Tuple(Vec<Type>)`                                                 | `ast.rs:450`     | **Retain**                                 | Consumed by `bytecode.rs:2374`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| 14  | `Fn { params, return_type }`                                       | `ast.rs:463-466` | **Retain**                                 | Consumed by `src/frontend/core/types/mono.rs:960` (`From<ast::Type> for MonoType`) and `src/formatter/handlers/types.rs:36` (type-position rendering). (The original `bytecode.rs:2366` referred to `IrType::Fn` and disappeared with removal of 6.2's `ir::Type` alias and lossy bridge.) **Field reshaping `params: Vec<Type>` → `Vec<Param>` (names and types together) follows 6.8.1 (D54)**—the names from `Assign.signature_params` move here; see 6.5.2. **Completed (WBS 6.8.1, 2026-10-30)**: `Param` gained `anonymous` / `from_type` / `is_named`; unnamed parameters (pure type positions) are synthesized with empty names, leaving this table's “net effect” unchanged; `Param` has a hand-written `Debug` implementation (unnamed parameters print as their carried type ⇒ zero IR snapshot drift; see 5.6) |
| 15  | `Option(Box<Type>)`                                                | `ast.rs:455`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:770` is a match arm); 2 AST→AST reconstruction sites (`function.rs:427`/`600`) rewritten in the same batch as 6.3.2. `types.rs:392-396` already states that it follows the `Generic` path                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      |
| 16  | `Result(Box<Type>, Box<Type>)`                                     | `ast.rs:456`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:771` is a match arm); 2 AST→AST reconstruction sites (`function.rs:431`/`602`) rewritten in the same batch as 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 17  | `Generic { name, name_span, args }`                                | `ast.rs:457-461` | **Retain**                                 | The actual representation of `Result` / `Option` / `String` / `Bytes` (`types.rs:397-399`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| 18  | `AssocType { host_type, assoc_name, assoc_name_span, assoc_args }` | `ast.rs:463-471` | **Remove**                                 | Zero construction in the parser-forward direction (the syntactic layer has no path that produces `::` associated types); **2 AST→AST production reconstruction sites**: `function.rs:456` (`substitute_type_ast`) and `function.rs:623` (`substitute_type_in_ast`), rewritten in the same batch as 6.3 (registered by 6.3.2). **D8 unchanged**: the definition is based on the forward direction; if associated-type syntax is enabled in the future, a new proposal at that time defines it anew                                                                                                                                                                                                                                                                                                                          |
| 19  | `Sum(Vec<Type>)`                                                   | `ast.rs:472`     | **Remove**                                 | Zero construction in the parser-forward direction (`mono.rs:814` is a match arm); 2 AST→AST reconstruction sites (`function.rs:467`/`632`) rewritten in the same batch as 6.3.2                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 20  | `Literal { name, name_span, base_type }`                           | `ast.rs:476-482` | **Retain**                                 | Has production construction site `types.rs:571`; RFC-027 const generics                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| 21  | `Ptr(Box<Type>)`                                                   | `ast.rs:485`     | **Retain**                                 | Raw pointer type in unsafe blocks                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| 22  | `Ref { mutable, inner, span }`                                     | `ast.rs:488-492` | **Retain**                                 | Borrow notation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| 23  | `MetaType { name_span, args }`                                     | `ast.rs:497-504` | **Retain**                                 | Has production construction sites `types.rs:100`, `declarations.rs:573`; RFC-010                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| 24  | `ConstExpr(Box<Expr>)`                                             | `ast.rs:506`     | **Retain (and mark as compile-time-only)** | Has production construction site `types.rs:160`. It is the only variant in `Type` that embeds an `Expr`, and the IR layer must not carry it; see 6.1                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| 25  | `Paren(Box<Type>)`                                                 | `ast.rs:518`     | **Retain**                                 | RFC-004 currying terminator; `split_curry` depends on its existence                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| 26  | `NamedParen { param, param_span, inner }`                          | `ast.rs:533-540` | **Migrate**                                | The semantics (binder name) move to the typechecker, while the AST retains only syntax. See 5.6. **Completed (WBS 6.5.2, 2026-10-30)**: the node is retained; `checker/refinement.rs` explicitly extracts `param` as the binder; the `ast.rs` comment now states “parameter-position formal names belong to `Type::Fn.params`; this node only carries the return-position binder”                                                                                                                                                                                                                                                                                                                                                                                                                                          |

**Net effect: 26 → 13 variants** (13 removed, 1 migrated, 12 retained).

> **The reverse bridge and AST→AST reconstruction must be handled before removing variants**:
> `function.rs:507-529` (`mono_to_ast_type`) recorded in 2.2 reconstructs seven items in rows 2-8 of
> this table; in addition, the AST→AST reconstruction recorded in 2.2.2 covers five variants / 10
> sites within the 13-name list (2 each for Union/Option/Result/Sum/AssocType). Both categories of
> reconstruction sites must be handled in the same batch as 6.3.1; otherwise the change either
> silently alters behavior (see 6.3 #47) or fails to compile.

> **How `AssocType` is handled**: **D8 remains unchanged**, and it is removed directly under D8 (5.2
> table row 18). The **definition is based on the parser-forward direction**: zero forward
> construction holds (the syntactic layer has no path that produces `::` associated types), so there
> is no need to modify D8 or add it to the whitelist. Its **2 AST→AST production reconstruction
> sites** (`function.rs:456`'s `substitute_type_ast`, `function.rs:623`'s `substitute_type_in_ast`)
> were registered by 6.3.2 and rewritten in the same batch as 6.3. The T1 gate's three-category
> breakdown reproduced this conclusion (all 26 variants matched one by one in the 6.0.1 commit).

### 5.3 `NameKind` and Elimination of the Synonym Table

**Problem**: `Type::Name { name: String }` uses an undifferentiated string to carry at least four
meanings—concrete type / type variable / constraint name (operator interface) / predicate name.
`src/frontend/core/parser/statements/declarations.rs:500-501` must determine “is this a predicate?”,
the same file at `510-512` must determine “is this an operator interface?”,
`src/frontend/core/parser/ast.rs:971` must determine “is this an operator interface?”, and the two
`name_used_as_type*` implementations in that same file (`name_used_as_type_in`, measured at 864) and
in `declarations.rs:42` must determine “is this a type reference?”—all through string comparison.

**Proposal: add a `kind` field to `Type::Name`, classified once by the parser.**

```rust
// Target shape (illustrative; line numbers are post-change)
Name {
    name: String,
    kind: NameKind,   // Added
    span: Span,
}

enum NameKind {
    Builtin,      // Builtin type name: Int / Float / Bool / ... → delegated to from_builtin_name
    UserType,     // User-declared type name (including Generic's std.result / std.option)
    TypeVar,      // Type variable: T / K / V
    Constraint,   // Operator interface / constraint name: Add / Ord / ...
    Predicate,    // Compile-time predicate: Terminates / Sorted / ...
}
```

**Key design point: classifying `NameKind` requires exactly the information the parser cannot
currently obtain** (the type environment, the table of declared operator interfaces, and the table
of declared predicates). Therefore, this field **cannot be classified independently inside the
parser**—it must be classified by an injected environment. This connects directly to 5.4.

**Disposition of the synonym table (WBS 6.1.2 landed, 2026-10-27, finalized by the user)**:

`MonoType::from_builtin_name` (`src/frontend/core/types/mono.rs:1121-1143`) is **retained, with
downgraded semantics**. Before the refactoring, it was a disambiguator that bridged two equivalent
AST representations. After `Type::Int(64)` was removed, `"Int"` had only one representation path,
and the function became **the sole name→type resolution table**.

Reasons for retaining it:

- It is the **sole cut point** for standard-library type names and language builtins (`src/std/*.rs`
  signature strings, `CONST_PARAM_TYPES`, and the LSP list all use it as their reference).
- The `DateTime` arm records a real fix (#338 collateral issue: `now()`'s return value could not be
  passed to `format_time`)—it is a **semantic alias**, not merely another capitalization variant of
  `Int`/`int`, so it was retained separately until P10 S11 (issue #513).

**Disposition result** (final definition = 15 builtin names; the temporary `DateTime` alias was
moved out by S11.1 (issue #513)—the bare name now reports E1003/E1002):

| Category                                                                                                                                                                                                                                               | Before                                              | Disposition                                                                                                                                                                                              |
| ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 15 builtin names                                                                                                                                                                                                                                       | Mixed into 13 arms with aliases                     | **One name per arm**: `Never` / `Void` / `()` / `Bool` / `Int` / `Int8` / `Int16` / `Int32` / `Int64` / `Float` / `Float32` / `Float64` / `Char` / `String` / `Bytes`                                    |
| Capitalization and abbreviation aliases (`int` / `int64` / `i64` / `int32` / `i32` / `int16` / `i16` / `int8` / `i8` / `float` / `float64` / `f64` / `float32` / `f32` / `bool` / `char` / `string` / `str` / `bytes` / `void` / `never` / `datetime`) | Retained                                            | **Removed** (22 spellings); **no lexer alias table**—corpus measurement found 0 noncanonical names (see the design judgment at the end of this section), so syntactic-layer compatibility is unnecessary |
| `()`                                                                                                                                                                                                                                                   | Shared an arm with `Void`                           | **Retained**—`()` is the type spelling of `Void` (standard-library signature strings use `() -> Void`), not another type                                                                                 |
| `DateTime`                                                                                                                                                                                                                                             | Shared an arm with `datetime` and lowercase aliases | Moved out (S11.1, issue #513—the alias arm was removed, and the bare name reports E1003/E1002)                                                                                                           |

**Net effect**: `from_builtin_name` = **14 match arms / 15 spellings / no aliases** (`()` shares an
arm with `Void`; the temporary `DateTime` alias was moved out by S11.1 (issue #513)). After the 22
spellings were removed, a noncanonical spelling in type position becomes a `TypeRef`, and
`TypeEnvironment::resolves_type_name` reports an unknown type—**it is no longer silently accepted**.
Previously, `add_builtin_types` also registered seven lowercase copies (`int` / `float` / `bool` /
`string` / `void` / `never` / `char`) in the type table, effectively creating a second alias table;
those copies were removed in the same batch.

This acceptance surface has **two permanent gates**:

1. Positive and negative unit cases in `src/frontend/core/types/tests/mono.rs` (the expected
   `MonoType` for each of the 15 names; the negative case already asserts
   `from_builtin_name("DateTime") == None`—`DateTime` no longer maps to `Int(64)`);
2. **T2.5, the “removed-spelling sentinel,”** in `tools/type-tables --report`—if any of the 23
   removed spellings (the 22 finalized by 6.1.2 plus `DateTime` moved out by S11.1) is added back to
   the resolution table, the report immediately counts it as **unregistered drift** (there is no
   disposition that can be registered: that would be a rollback).

**Merging the two `name_used_as_type*` implementations**: the two duplicate implementations recorded
in 2.4 must be merged; otherwise, the classification information provided by `NameKind` can be
bypassed by two independent string-comparison implementations. The merged implementation is placed
in `parser/ast.rs` (next to the `Type` data), and `declarations.rs` calls it; the `is_predicate`
short-circuit reads `NameKind::Predicate`, while `Struct` / `NamedStruct` field recursion uses the
newer, more complete version at `ast.rs:894-905`.

**Ownership of `CONST_PARAM_TYPES`**: the const generic parameter name table `CONST_PARAM_TYPES`
(`src/frontend/core/parser/ast.rs`, measured 855-858) partially overlaps with the full set handled
by `from_builtin_name` (see 2.3). After `NameKind::Builtin` is introduced, the decision in
`extract_generic_param_names` (same file, measured 932) can be changed to “`kind == Builtin` and the
name is in the accepted const-parameter set,” explicitly connecting the two sources of knowledge;
the definition of the const-parameter subset is validated by the T2 gate; see 5.7.

> **Design judgment**: if a `.yx` corpus file contains a type annotation such as `i64` / `int`,
> normalizing it to `Int` changes that file's **diagnostic position** (but not its diagnostic code).
> C3 permits this (messages and ordering may be normalized), but the baseline must be recorded in
> phase 1. **Measurement (P6 6.0, 2026-10-27)**: a full scan of `tests/yaoxiang` (316 `.yx` files) +
> `tests/yaoxiang-multifile` + `src/std` found **0 noncanonical names in actual type positions**;
> the 16 raw token hits were adjudicated one by one as 12 strings + 4 comments (both `i64` / `f64`
> occurrences were in comments). Therefore, 6.1's name normalization **does not change the
> diagnostic position of any corpus file**, and **no baseline needs to be regenerated**.
>
> **Retest (P6 6.1 closure, 2026-10-28)**: 6.1.1 rescanned the **22** finalized spellings. The
> 2026-10-27 measurement used a **narrow scope** (counting only 14 integer/floating-point-family
> spellings and excluding namespace usage in `src/std`), hence the record “16 raw token hits = 12
> strings + 4 comments.” The retest covered 393 files: 316 `.yx` files in `tests/yaoxiang` + 39 in
> `tests/yaoxiang-multifile` + 38 in `src/std`, with **308 matching lines**. There were only **2
> type-position candidates, both inside `//` comments**
> (`tests/yaoxiang/06-compile-errors/runtime/int_overflow.yx:5`'s `i64::MAX`, and
> `tests/yaoxiang/99-demos/compare_rust_side_by_side.yx:17`'s `-> f64`) ⇒ **0 actual type
> positions**. The remaining hits were adjudicated as string literals / comments / `std.string`
> module names and namespace access / `Json` variant names / `void` literals; **none was a type
> annotation**. The conclusion remains consistent with 6.0: 6.1's name normalization **does not
> change the diagnostic position of any corpus file**, and **no baseline needs to be regenerated**.

### 5.4 Data Flow for Predicate and Type Names

**Current data flow** (a closed loop inside the parser + 2 boundary crossings):

```
ast.rs (extract_generic_param_names, :930)  ─┐
declarations.rs:509                          ─┴─→ typecheck::operator_interfaces::spec()   ✗
declarations.rs
  ├─ declare_predicate()      ← parser_state.rs:46（parser 自持，仅本遍已解析的声明）
  ├─ n == "Terminates"        ← 硬编码字面量（declarations.rs:499）
  └─ （上述越界调用）
```

**Target data flow** (injected, with no boundary crossing):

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

**Changes by file**:

| File                                                                                                          | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| ------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `src/frontend/core/parser/probe.rs` (new)                                                                     | Defines `trait TypeEnvProbe`, providing four pure query methods: `is_constraint` / `is_predicate` / `kind_of` / `knows_builtin_types`. **The trait is defined in L2 and implemented by L3**—this is legitimate dependency inversion. **The landed method names are authoritative in this table** (the original design's `is_type_var` / `is_builtin_type` were not adopted: a type variable's identity is determined structurally by its declaration site, not by its name, so that criterion is omitted; builtin-name classification is instead provided by `kind_of`, and `knows_builtin_types()` declares whether the probe holds the builtin type-name table) |
| `src/frontend/core/parser/parser_state.rs:46-58`                                                              | `declare_predicate` / `is_predicate_name` are retained (for accumulation within the current pass); a `probe: &'a dyn TypeEnvProbe` field and `probe()` accessor are added (**borrowed rather than `Box`ed**). **The landed state also adds a `kind_of()` accessor**—predicates declared in the current pass take priority, and the rest are delegated to the probe; this is the sole entry point for name classification                                                                                                                                                                                                                                          |
| `src/frontend/core/parser/statements/declarations.rs:498-499`                                                 | Remove `n == "Terminates"`; replace it with `state.probe().is_predicate(n) \|\| state.is_predicate_name(n)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `src/frontend/core/parser/statements/declarations.rs:508-511`                                                 | Remove the `crate::frontend::core::typecheck::operator_interfaces::spec(n)` call; replace it with `state.probe().is_constraint(n)`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `src/frontend/core/parser/ast.rs:930`                                                                         | Remove the `crate::frontend::core::typecheck::operator_interfaces::spec(name)` call. `ast.rs` defines `Type` / `Expr` / `StmtKind` and must not hold an environment dependency—this function must instead accept a `&dyn TypeEnvProbe` parameter; see below                                                                                                                                                                                                                                                                                                                                                                                                       |
| All **40** parser construction sites (`ParserState::new` is the sole constructor; **4 production + 36 test**) | Accept a `probe: &'a dyn TypeEnvProbe` parameter. The **default implementation `NullProbe` (everything returns false)** ensures parser unit tests remain unaffected; the production entry point's default probe is `BuiltinProbe` (the compiler's builtin closed set), with injection seams `parse_with_probe` / `parse_expression_with_probe`. (**The original design's “5 construction sites” was a pre-survey estimate; the measured value is 40**—`Parser::new` does not exist, and `ParserState::new` is the only constructor)                                                                                                                               |

**The `extract_generic_param_names` signature issue**:
`pub fn extract_generic_param_names(params: &[Param]) -> Vec<GenericParamName>` at `ast.rs:891` is a
free function that receives no context. Once the boundary-crossing call at `ast.rs:930` is removed,
it needs an `is_constraint` decision, so the signature must gain a `probe: &dyn TypeEnvProbe`
parameter. Callers (including `parser/tests/ast.rs`) must pass `&NullProbe` accordingly.

**When `NameKind` is classified**: when `types.rs:162-165` constructs `Type::Name`, it uses
`state.probe()` to classify `kind`, fixing it once so that no subsequent match arm needs string
comparison.

**This eliminates all 3 entries in RFC-039 routing table C**—two of them already involved only
parser-internal functions under the definition in 2.4; the genuine cross-layer references are the
two locations `declarations.rs:509` and `ast.rs:930`, both covered by this section.

### 5.5 Merging `Expr::FnDef` (Completed: WBS 6.5.1, 2026-10-30)

**Proposal: remove `Expr::FnDef`; function definitions uniformly use `Expr::Lambda` +
`StmtKind::Assign`.** This was already the **active path** (`pratt/nud.rs` constructs
`Expr::Lambda`, and `parser/statements/declarations.rs` constructs `StmtKind::Assign`; see 2.6); the
`FnDef` branch was a never-executed parallel implementation.

**Final state**: the variant definition and all **15** production consuming arms were **removed in
the same batch** (Rust's exhaustive `match` makes “definition + added arms” an atomic unit; see
“registration ①” in the commit message for task 6.5). Baseline consumption sites are classified as
follows:

| Category                                                                       | Count | Disposition                                                                                        |
| ------------------------------------------------------------------------------ | ----- | -------------------------------------------------------------------------------------------------- |
| Variant definition                                                             | 1     | Remove                                                                                             |
| Exhaustive match arms (`Expr::span()` / `expr_end_line()` / `get_expr_span()`) | 3     | Remove (otherwise compilation fails)                                                               |
| Non-exhaustive match arms + or-patterns with `_ => Span::dummy()`              | 10    | Remove (after removal, control falls to the fallback; retaining them would leave a silent surface) |
| Non-exhaustive `if let`                                                        | 2     | Remove (after removal, they can never match, with no error or warning)                             |
| Test construction sites                                                        | 3     | Rewrite as `Expr::Lambda` + `Assign` (test cases are not removed)                                  |

**No behavior change**: `Expr::Lambda` has `params: Vec<Param>`, `body: Box<Block>`, and `span`,
structurally identical to the first three fields of `FnDef`; the `name` field unique to `FnDef` has
no use at the `Expr` layer (the name is on `StmtKind::Assign.target`).

**Risk and mitigation (originally planned, now landed)**: the 2 non-exhaustive `if let` sites become
impossible to match after the refactoring—no error and no warning. The mitigation is **compile-time
enforcement**: after the variant is removed, any new `if let Expr::FnDef` fails to compile directly
because the variant no longer exists; **no gate is needed**.

**Per-site disposition table, test migration, and measured figures**: see the commit message for
task 6.5.

### 5.6 Disposition of `signature_params` and `NamedParen` (Implemented: WBS 6.5.2 + 6.8.1, 2026-10-30)

**`StmtKind::Assign` / `StmtKind::TypeDefinition`'s `signature_params: Vec<Param>` → remove.**

Rationale: its reason for existing (the comment formerly at `ast.rs:244`) was “for typechecker use
by `classify_generic_params`”—a **dedicated slot reserved by the statement AST for the
typechecker**, redundantly transporting another representation of the parameters.

**The implementation approach differs in one important respect from this section's initial draft**
(corrected after phase 1 verification). The initial draft proposed “recompute the data in place from
`Lambda.params`,” but `Lambda.params` contains the **filtered** value-parameter list (type-position
and constraint-position parameters removed), whereas `classify_generic_params` /
`extract_generic_param_names` require the **unfiltered** original signature list. The actual
implementation therefore first moves the names into the sole carrier and only then removes the old
field:

1. 6.8.1 first reshapes `Type::Fn.params` from `Vec<Type>` to `Vec<Param>` (names and types
   together, reusing the existing `Param`—no second structure and no parallel arrays);
2. 6.5.2 then removes the two `signature_params` fields: `Assign` obtains them from
   `type_annotation`, while `TypeDefinition` changes to carry the declaration signature
   `type_annotation: Option<Type>` (the same carrier as `Assign`);
3. The sole access point, `Type::fn_params_flat`, flattens the `Type::Fn` chain (curry groups are
   expanded in order, with `Paren` / `NamedParen` treated as transparent); `NamedParen`'s binder is
   not included and is interpreted explicitly by the typechecker; see below.

> **Risk-verification conclusion**: the initial draft's concern about the difference between
> “unfiltered” and “filtered” was valid—but **it is not a problem**: the flattened result and the
> old `signature_params` are element-for-element from the same source (the same `Param` nodes), so
> generic-classification results are unchanged. The evidence is 356/356 corpus files, zero drift
> across 216 IR snapshots, and a fully green `cargo test --all` (see the record in the commit
> message for task 6.5). The initial draft's “use `Lambda.params`” approach would have changed
> generic-classification results and was **not adopted**.

**`Type::NamedParen` (`ast.rs:533-540`) → retain the node, but move binder semantics out (completed:
6.5.2, 2026-10-30).**

The comment at `ast.rs:518-532` records its **sufficient reason for existing** (see 2.7): if `r` is
lost from `(r: P(m))`, the typechecker can only guess that “a free variable outside scope in a
constraint is the return-value formal parameter,” and would **silently substitute the undeclared `m`
as well** (annotated as an “observed defect” in the comment).

Therefore, it **cannot simply be removed**—that would reintroduce a correctness defect that has
already been fixed. The correct disposition is:

1. `NamedParen { param, param_span, inner }` is retained as a **purely syntactic node**; `param` /
   `param_span` carry source facts only and do not bear type-layer binder semantics.
2. Interpretation of the binder moves to the **typechecking layer**: when consuming `NamedParen`,
   the typechecker **explicitly** extracts `param` as the binder
   (`src/frontend/core/typecheck/checker/refinement.rs:421`). This is “reading a field of a
   syntactic node,” analogous to an `Expr` embedded in `ConstExpr`—the syntactic node provides facts
   and the semantic layer interprets them.
3. The comment changes from “the typechecker can only guess” to “formal parameter names in parameter
   positions belong to `Type::Fn.params`; this node only carries the **return-position** binder.”

> **Path correction**: the `sema/` used in this section's initial draft is the **target** directory
> name under RFC-039 D1's rename; the semantic-layer directory in the current repository is
> `src/frontend/core/typecheck/` (the rename belongs to batch 6.7 and has not yet been performed).
> All code paths in this document are written according to the pre-rename current state; see
> “Directory Renaming and This Document's Paths.”

**Why this is a “migration” rather than a “removal”**: the syntax tree must represent source code
losslessly. `r` really does exist in the source, and the AST cannot pretend otherwise. The problem
is not the node's existence, but the failure to explicitly assign responsibility for semantic
interpretation.

### 5.7 Build-Time Type-Table Gates

**The reference implementation has already been validated in this repository**: `build.rs:19-37`
invokes `parse_registry` / `validate` from `tools/code-tables`, checking uniqueness, segment
allocation, and Chinese-language completeness for 145 error codes, and calls `panic!` directly when
`is_ok()` is false; `build.rs:39-54` further compares the Markdown code table in RFC-013 item by
item and likewise calls `panic!` on a mismatch. **RFC-013 documentation and code therefore remain
consistent at all times**—`tools/code-tables/Cargo.toml:15-16` has only one dependency,
`serde_json`, and the validation logic is text-level parsing with no dependency on syn.

The type tables currently have **no comparable gate**. This document adds a mechanism of the same
form.

**New crate**: `tools/type-tables` (`Cargo.toml` depends only on `serde_json`, symmetric with
`code-tables`). Its checks are as follows (the T3 column was removed on 2026-10-30, with the removal
record retained):

| #                                                                   | Check                                                                                                                                                                                                                                                                                                                                                                                                            | Inputs                                                     | Failure condition                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Remedy                                                                                                                                                                                                                                                                                                                                                                                     |
| ------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **T1 Construction-site breakdown**                                  | Scan the `pub enum Type` variant list in `src/frontend/core/parser/ast.rs`; under `src/`, count each variant's construction sites in **three categories** (① parser-forward ② AST→AST reconstruction ③ reverse-bridge reconstruction; excluding `tests/` and `*/tests/*`). Reconstruction locations (②③) are driven by the `REBUILD_FUNCTIONS` table in `scan.rs` and reconciled against the source item by item | Variant list + three-category hit tables + survey baseline | ① A variant has **zero forward construction** and is not registered; ② A registered variant gains a forward construction site; ③ A registered wildcard-arm fallback exemption no longer matches; ④ An **unregistered wildcard-arm fallback site** exists (fallback exemptions must be registered individually and must not be generalized to every wildcard arm); ⑤ **Survey-baseline drift (T1.6)**: a variant's total/forward/AST→AST/reverse-bridge counts differ from `SCOUT_BASELINE` (decision 2A); ⑥ **The reconstruction-location registry does not match the source**: a registered reconstruction function has no function with the same name in the source (renamed/deleted without synchronization); ⑦ **The definition and baseline are from different generations**: the current `REBUILD_FUNCTIONS` differs from the frozen definition snapshot `SCOUT_BASELINE_CALIBER` (definition revision) (6.6.3) | Remove the variant; or register a rationale / remove an invalid registration (see 5.2 and `REGISTERED_ZERO_FORWARD`); refresh `SCOUT_BASELINE` with reproducible evidence (including construction-site file:line) when the baseline drifts; a definition change must refresh both the definition snapshot and baseline figures in the same batch; synchronize the registry with the source |
| **T2 Synonym table and repository-wide name-list consistency**      | The `from_builtin_name` match table in `types/mono.rs` + `CONST_PARAM_TYPES` in `sema/probe.rs` (moved back from `parser/ast.rs` to L3 by WBS 6.6.9) + the LSP builtin type-name list at `src/lsp/world.rs:182`                                                                                                                                                                                                  | Three tables                                               | A type name exists in one table but is not recognized by another (compared according to each table's semantic mapping rules); **Since WBS 6.1.2, T2.5, the “removed-spelling sentinel”: adding back any of the 22 removed spellings reports failure**                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | `type-tables --fix` fills the gaps in both directions                                                                                                                                                                                                                                                                                                                                      |
| ~~**T3 Builtin type names consistent with RFC-011 documentation**~~ | Originally planned: the canonical-name set from `from_builtin_name` + the type table in `docs/src/rfc/accepted/011-generic-type-system.md`                                                                                                                                                                                                                                                                       | —                                                          | **Removed by user ruling on 2026-10-30 (the comparison target does not exist)**: RFC-011 is a generic type-system design and its body has no table with builtin type names as columns                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | — (not applicable; see the explanation after the table for the removal rationale and coverage)                                                                                                                                                                                                                                                                                             |
| **T4 Exhaustiveness of `Type → MonoType`**                          | The `Type` variant list vs the match arms in `types/lower.rs`                                                                                                                                                                                                                                                                                                                                                    | Two tables                                                 | A variant has no corresponding arm, or an arm has no corresponding variant                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            | Add an arm / remove an arm                                                                                                                                                                                                                                                                                                                                                                 |

> **T3's removal and T2's coverage scope (user ruling, 2026-10-30)**: T3's **comparison target does
> not exist**. RFC-011 is a generic type-system design, and its body has no table with builtin type
> names as columns. The first implementation had to treat “all inline-code tokens in Markdown table
> rows that are entirely capitalized identifiers” as the documentation-side definition, which
> inevitably produced an empty shell of differences requiring no disposition (16 registrations: 3
> documentation-only and 13 code-only, with no way to determine which is correct). Therefore, this
> check, its 16 registrations, and the corresponding sections in the `--report` / `--json` output
> were **removed in the same batch**, with no placeholder left in the code.
>
> **The only carriers of builtin type names are three code-side lists, all of which are now
> reconciled name by name by T2**: ① `from_builtin_name` (`src/frontend/core/types/mono.rs`;
> acceptance surface = 15 canonical names, no aliases—the temporary `DateTime` compatibility alias
> was moved out by S11.1 (issue #513), and `--report` T2.1 measured “14 arms / 15 spellings,” with
> the first spelling in each arm being canonical; the 22 in-implementation spellings removed by
> 6.1.2 and the migrated `DateTime` are guarded by the 23-entry T2.5 sentinel); ②
> `CONST_PARAM_TYPES` (`src/frontend/core/sema/probe.rs:57`—moved to L3 by WBS 6.6.9; semantically a
> **subset** of ①, check code C1); ③ the LSP builtin type-name list (`src/lsp/world.rs`;
> semantically a **superset** of ①, check codes C2 / C3). There is no equivalent list on the
> documentation side: the authoritative landing point for a new builtin name is ①, and T2 reports
> gaps in ②③ as **unregistered drift**.

**T4 implementation note**: Rust's exhaustive match already guarantees the “variant → arm” direction
at compile time. T4's value lies in the **reverse** direction—detecting stale arms in `lower.rs`
that point to deleted variants. Such code would already fail to compile when the variant was
deleted, so T4 is in fact redundant. **T4 is therefore downgraded to a CI assertion** (`cargo build`
succeeding is sufficient) and does not enter `build.rs`'s `panic!` path. **T1/T2 are the two checks
that genuinely require text parsing** (T3 was removed, as described above).

**T1's failure form (6.6.2, user ruling 2A on 2026-10-30)**: T1 has changed from “report only” to a
**hard build failure**—`build.rs` calls `type_tables::build_gate(root)`: `Ok(summary)` prints one
`cargo:warning` line (an informational line, not a violation), while `Err(details)` calls `panic!`
and rejects the build. **All six categories of violation use the same failure path** (see ①–⑤ and ⑦
above; ⑥ belongs to the scanner's failure path, “the reconstruction-location registry does not match
the source,” and, like a definition/baseline generation mismatch introduced by 6.6.3, fails directly
but is not counted as a gate-violation category). Each error includes the **variant name** and the
construction-site / fallback-site / variant-definition-line `file:line`; baseline drift likewise
includes this information (following the 6.6.3 review's F1: previously only the counts were
provided, leaving readers unable to determine where to look). Failure to complete the scan itself
(file parse failure or incomplete definition) also counts as failure and **must not be downgraded to
“pass.”** The registration mechanism is retained with empty tables: `REGISTERED_ZERO_FORWARD` and
`DEAD_VARIANTS_03` are currently empty (after 6.3 removed the 13 dead variants, no zero-construction
variants remain). T1.7's “registration no longer holds / exemption no longer matches” alarms and
injection-based verification (`*_with(registry)`) continue to work—a newly introduced
zero-construction variant must be removed or registered with a rationale, or the build fails.

**Single source of truth for reconstruction locations (6.6.2, user ruling 1A)**: classification into
the second category / reverse bridge is driven by the `REBUILD_FUNCTIONS` table in `scan.rs`
(**file + function name → category**). `Type::without_fn_param_names` (the fidelity-preserving
reconstruction introduced by batch 6.5: it recreates an existing AST type to remove type-position
parameter names and has a sole consumer, normalization before entering the IR in `ir_gen.rs`;
**removed with the IR-carrier narrowing in 6.6.12**, and its registration and definition snapshot
were removed in the same batch) is classified under the second category, **AST→AST reconstruction**.
It was previously counted as parser-forward, inflating the forward count of 11 variants by one each
(`Name` / `ConstExpr` use `self.clone()` and therefore produce no site). The registry is reconciled
**item by item** against the source: if a registered function has no same-named `fn` in the source,
the scanner reports an error and **must not silently fall back to the forward category**; otherwise,
after a rename or deletion, reconstruction sites could masquerade as construction sites.

**The baseline pins two things (6.6.3 review F1/F2)**:

1. **The source tree**—`SCOUT_BASELINE_REV`: point counts are meaningful only for the same source
   tree;
2. **The counting definition**—`SCOUT_BASELINE_CALIBER_REV` + `SCOUT_BASELINE_CALIBER` (= the frozen
   snapshot of `scan.rs::REBUILD_FUNCTIONS` at that revision, recorded as “file + function →
   category key”). The snapshot is deliberately **not stored in the same table as the registry**:
   storing them together would allow both to change simultaneously, making definition changes
   invisible to the gate.

The gate performs a machine-checked reconciliation between the snapshot and the current registry
(`baseline::caliber_drift`, modeled on `scan::missing_rebuild_functions`): adding or removing a
reconstruction function, or changing a function's category, reports “**the definition and baseline
are from different generations**” (including the definition revision and an itemized diff) and
**skips** baseline-drift comparison. Point counts across different definitions are not comparable,
and continuing the comparison would disguise a definition change as numerical drift. The `--report`
T1.6 section prints the baseline revision and **definition revision**, allowing readers of the
report or script to reproduce the counts using those two revisions.

**T1's two implementation difficulties and mitigations**:

1. **Distinguishing construction sites from match arms** requires syntax analysis. The repository
   root `Cargo.toml` has **no `syn` dependency**, and `tools/code-tables` likewise has only
   `serde_json`. Mitigations:
   - **Preferred**: add `syn` to `tools/type-tables` only (without changing the root crate). `syn`
     is standard practice, and the gate crate is independent of the compiler.
   - **Fallback**: reuse the existing `tools/extract_arm.py` line-level heuristic in the
     repository—construction sites are on the right side of `=` or in function-argument position,
     whereas match arms are on the left side of `=>`. The number of `=>` occurrences is used as an
     approximation.
   - **Conservative starting point (completed in this order)**: when T1 first shipped, it **only
     reported and did not fail** (`cargo:warning`), allowing one full baseline to be established on
     unmodified code before changing it to `panic!`—starting with 6.0.1, it reported only, and
     **6.6.2 (2026-10-30) changed it to `panic!`**. By the time it became strict, the baseline had
     already been refreshed under the same definition to match all 13 rows. This follows the
     established approach of “a new CI gate may initially be red; establish the baseline first.”
2. **Reverse bridges and AST→AST reconstruction sites must be classified separately.** Section 2.2
   records the two `MonoType → ast::Type` reconstructions at `bytecode.rs:2353-2390` and
   `function.rs:507-529`; section 2.2.2 records the two AST→AST substitution functions in
   `function.rs` (15 variants / 28 sites, including 5 variants / 10 sites in the 13-name list). If
   T1 mixed these with forward construction, `Int` / `Float` / `Bool` / `Char` / `Void` / `String` /
   `Bytes` and `Union` / `Option` / `Result` / `Sum` / `AssocType` would be classified as having
   construction sites and exempted from removal, directly contradicting the disposition table in
   5.2. T1's report must separate the three categories of construction site, and **fallback
   exemptions apply only to individually registered entries** (currently only the `Void` parser
   error fallback at `types.rs:836`), never to every wildcard arm.

**Gate coverage (implemented, 6.6.2, user ruling 2A on 2026-10-30)**: `build.rs` calls
`type_tables::build_gate(root)` immediately after the `code-tables` validation block, using the same
`panic!`-based build-rejection form—`Ok(summary)` prints one `cargo:warning`, while `Err(details)`
calls `panic!("Type-table gate T1 failed (build rejected): …")`. **All six categories of violation
use the same failure path**: an unregistered zero-construction variant / a registered variant that
has gained a forward construction site / a registered exemption that no longer matches / an
unregistered wildcard-arm fallback site / **a definition and baseline from different generations** /
**survey-baseline drift (T1.6)**. Each error includes the variant name and the construction-site,
fallback-site, or variant-definition-line `file:line` (drift entries include construction-site
locations as of 6.6.3). Failure to complete the scan itself (for example, a file parse failure) also
counts as failure and **must not be downgraded to “pass.”**

## Detailed Design

### 6.1 Impact on the Type System

| Affected area                                                | Assessment                                                                                                                                                                                                                                                                                                                                                                                                           |
| ------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Type inference (`inference/`)                                | **No impact**. Inference consumes `MonoType` throughout and does not touch `ast::Type` variants                                                                                                                                                                                                                                                                                                                      |
| Solver (`types/solver.rs`)                                   | **No impact**. `pub fn unify` (`solver.rs:411`), `types/substitute.rs:112`'s `substitute`, and `types/mono.rs:649`'s `substitute` all operate on `MonoType`                                                                                                                                                                                                                                                          |
| Constant evaluation (`types/eval/`)                          | **No impact**. `eval/const_eval.rs` (1,128 lines), `eval/dependent_types.rs` (`check_structural_termination` at `478`), and `eval/reducer.rs:572`'s `unify` all operate on `MonoType`                                                                                                                                                                                                                                |
| Monomorphization (`middle/passes/mono/`)                     | **Changed (WBS 6.3, 2026-10-29)**. Eight matches of `AstType::NamedStruct` / `AstType::AssocType` at `mono/function.rs:358`, `362`, `451`, `456`, `554`, `558`, `618`, and `623`—the disposition of `AssocType` was removal, and all eight were synchronized accordingly. **`mono_to_ast_type` at `function.rs:507-529` was also changed** (see 6.3's #47; it now uses `canonical_name` + structural reconstruction) |
| IR construction (`middle/core/ir_gen.rs`)                    | **Completed (WBS 6.5.2, 2026-10-30)**. The `named_struct` match converged with 6.3; the former direct read of `signature_params` through `let params: Vec<MonoType>` was replaced by flattening through `Type::fn_params_flat` (the verified conclusion in 5.6: an unfiltered list from the same source as the old field)                                                                                            |
| Bytecode serialization (`middle/passes/codegen/bytecode.rs`) | **Requires changes**. `type_id_to_monotype` at `codegen/bytecode.rs:492-495`, the encoding loop at `351-352`, and the assembly at `632`                                                                                                                                                                                                                                                                              |
| Interpreter (`backends/interpreter/`)                        | **Requires changes**. `image.rs:44`'s `type_table: Vec<ir::Type>` changes to `Vec<MonoType>`; `repl/eval.rs:369-370` formats type names by `type_table` index, and the element-type change affects the `{:?}` output format                                                                                                                                                                                          |
| RFC-027 compile-time types                                   | **Requires changes**. `Type::ConstExpr` is retained but marked **compile-time-only**; it disappears after `Type → MonoType` (`types/lower.rs`) and is never visible to the IR                                                                                                                                                                                                                                        |

**IR-layer type discipline (to be inherited by 04-ssa)**: after convergence, IR type annotations may
use only the **resolved subset** of `MonoType`. `Type::ConstExpr` / `Type::Literal` /
`Type::MetaType` / `Type::Paren` / `Type::NamedParen` are **compile-time-only variants** and must
not appear in `BytecodeFunction`, instruction operands, or `type_table`. This discipline must be
enforced by the “type consistency” invariant of 07's first-layer validator. `ast::BinOp::Assign` /
`ast::UnOp::Deref` (2.5) are the expression-side counterparts of the same problem—they may occur
inside `ConstExpr` and therefore must not descend into IR type annotations either.

### 6.2 Runtime Behavior

**This document does not change any runtime behavior.** The basis is:

1. The 13 removed variants have no construction sites in the **parser-forward** direction (`Void`'s
   single forward site was an error fallback—**WBS 6.3 changed that fallback to `Type::Name{"()"}`
   and removed the gate exemption registration**, so there are now no forward construction sites) →
   the parser does not produce them (the reverse-bridge and AST→AST reconstruction dispositions are
   covered by 6.3's #28 / #47 and the 10 sites in 6.3.2, all implemented).
2. `ir::Type` is an alias of `ast::Type` → changing it back to `MonoType` does not change the set of
   types, only the **carrier**.
3. The **loss** in `From<MonoType> for IrType` (8 variants → `Void`) no longer occurs after the
   change—this **may** change the behavior of some programs (types that were previously lost are now
   retained). **This is the only direction of behavioral change, and it is a fix rather than a
   regression**, but 07's third-layer corpus differential testing must confirm that there are no
   regressions.

**Semantic change points requiring focused attention**:

| Location                | Current state                                                                                 | After convergence                               |
| ----------------------- | --------------------------------------------------------------------------------------------- | ----------------------------------------------- |
| `bytecode.rs:2371-2376` | `Generic` other than `String`/`Bytes`/`Tuple` → `IrType::Void`                                | Retains the real `MonoType::Generic`            |
| `bytecode.rs:2378-2385` | `Struct`/`Enum`/`Ref`/`TypeVar`/`TypeRef`/`Union`/`Intersection`/`AssocType` → `IrType::Void` | Retains the real `MonoType`                     |
| `bytecode.rs:2386-2387` | `_ => IrType::Void` fallback                                                                  | **Removed** (an exhaustive match is sufficient) |

> **Design judgment**: these 8 variants currently all collapse to `Void`, meaning that **every code
> path that depends on signature bytecode (the interpreter's arity/type checks and the serialization
> format) currently sees `Void`**. After convergence, these locations see the real types. **This is
> the document's only possible source of behavioral change, and its direction is “restoring correct
> information.”** If corpus differential testing finds a difference, it should be treated as
> **exposing an existing defect**, not as a regression introduced by this document. To verify this,
> construct a `.yx` program containing a `Ref` parameter and compare `dump_bytecode` before and
> after the change.

### 6.3 Compiler Change List

| #   | File                                                                   | Line                                             | Change                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Category                          |
| --- | ---------------------------------------------------------------------- | ------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------- |
| 1   | `src/frontend/core/parser/ast.rs`                                      | `435-438`, `448-449`, `455-456`, `472`           | Remove the `String`/`Bytes`/`Bool`/`Void`/`Union`/`Enum`/`Option`/`Result`/`Sum`/`Int`/`Float` variants (**completed: WBS 6.3.1, 2026-10-29**—all 13 variants removed and `ast::Type` converged to 13 variants)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                               | Pure removal                      |
| 2   | `src/frontend/core/parser/ast.rs`                                      | `428-431`                                        | Add a `kind: NameKind` field to `Name`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                        | Data flow                         |
| 3   | `src/frontend/core/parser/ast.rs`                                      | `37-43` (original variant location, **removed**) | Remove `Expr::FnDef` (**completed: WBS 6.5.1, 2026-10-30**—the variant definition and all 15 production consuming arms removed in the same batch, with zero references within `src/`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Pure removal                      |
| 4   | `src/frontend/core/parser/ast.rs`                                      | `244-245`                                        | Remove `Assign.signature_params` (**completed: WBS 6.5.2, 2026-10-30**—the same-named field was removed from `TypeDefinition` in the same batch, which now carries `type_annotation`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Pure removal                      |
| 5   | `src/frontend/core/parser/ast.rs`                                      | `1026` (original arm location, **removed**)      | Remove the `Expr::FnDef` or-pattern                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Follows #3 (completed)            |
| 6   | `src/frontend/core/parser/ast.rs`                                      | `519-532`                                        | Change the `NamedParen` comment to “syntax provides the binder name; semantic interpretation is in the **typechecking layer**” (**completed: WBS 6.5.2, 2026-10-30**—the comment changed to “parameter-position formal names belong to `Type::Fn.params`; this node only carries the return-position binder”; the initial draft's `sema/` is the target directory name under the D1 rename, while the current repository uses `src/frontend/core/typecheck/`)                                                                                                                                                                                                                                                                                                                                                                                 | Documentation                     |
| 7   | `src/frontend/core/parser/ast.rs`                                      | After `795-814`                                  | Add `pub enum NameKind`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Addition                          |
| 8   | `src/frontend/core/parser/probe.rs`                                    | New                                              | Add `trait TypeEnvProbe` + `NullProbe` (**completed: WBS 6.4.1, 2026-10-29**—the landed state also has `BuiltinProbe` and `NameKind`; the trait methods are `is_constraint` / `is_predicate` / `kind_of` / `knows_builtin_types`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Addition                          |
| 9   | `src/frontend/core/parser/parser_state.rs`                             | `46-58`                                          | Add the `probe` field and accessors (**completed: WBS 6.4.2, 2026-10-29**—the field is `&'a dyn TypeEnvProbe`, the accessors are `probe()` and `kind_of()`; `ParserState::new` is the sole constructor, and **all 40 construction sites are wired**: 4 production + 36 test)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Data flow                         |
| 10  | `src/frontend/core/parser/statements/types.rs`                         | `162-165`                                        | Use `state.probe()` to classify `NameKind` (**not done**: 6.4 introduced only the **classification enum + probe queries** and did not change the structure of `Type::Name`—fieldization would affect every production and test construction site and require the reverse bridge `mono_to_ast_type` to preserve `kind` faithfully, causing IR snapshots and corpus baselines to be regenerated and conflicting with this batch's C3 scope (zero drift); fieldizing `NameKind` is deferred until a second consumer appears)                                                                                                                                                                                                                                                                                                                     | Data flow                         |
| 11  | `src/frontend/core/parser/statements/types.rs`                         | `392-396`                                        | Update the comment (`Result`/`Option` follow `Generic`, already consistent with the facts; only add the variant-removal explanation)—**not done**: 6.4 did not change `types.rs` (the file's change surface was the fallback refactoring in 6.3), and this line is deferred together with #10                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Documentation                     |
| 12  | `src/frontend/core/parser/statements/types.rs`                         | `836`                                            | Remove the `_ => (Vec::new(), Type::Void)` fallback and return an explicit error—**WBS 6.3.1 changed the fallback to a let-else that explicitly returns `Type::Name{"()"}`** (the `Void` variant was removed; semantics and formatter output are byte-for-byte unchanged), but **the “return an explicit error” half was not done**—the original plan deferred it to 6.4's error-path refactoring, but **6.4 did not take over that path** (6.4 only injected type-name dependencies and did not change `types.rs`) ⇒ **6.5 did not take it over either** (that batch only reshaped representations and left the fallback path intact) ⇒ **it moved to 6.6**, where it is registered in 09's 6.6.1 row. The path is syntactically reachable (`semantic_tokens`'s `Name` arm records one extra dummy-span token; 0 corpus hits and zero drift) | Behavior                          |
| 13  | `src/frontend/core/parser/statements/declarations.rs`                  | `498-499`                                        | Remove `n == "Terminates"` and use `state.probe().is_predicate(n)` (**completed: WBS 6.4.3, 2026-10-29**—the landed state uses `ParserState::kind_of` to read `NameKind::Predicate`: predicates declared in the current pass take priority, and the rest are delegated to the injected probe)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Reverse dependency                |
| 14  | `src/frontend/core/parser/statements/declarations.rs`                  | `508-511`                                        | Remove the `typecheck::operator_interfaces::spec()` call (**completed: WBS 6.4.3, 2026-10-29**—now uses `state.probe().is_constraint(n)`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Reverse dependency                |
| 15  | `src/frontend/core/parser/statements/declarations.rs`                  | `472`                                            | Remove the `signature_params` argument—**completed (WBS 6.5.2, 2026-10-30)**: the field was removed from every construction site; in the same batch, the HashMap name table for the merged-name section was changed to positional alignment (the precondition already guarantees element-for-element matching names)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #4                        |
| 16  | `src/frontend/core/parser/pratt/mod.rs`                                | `47`                                             | Remove the `Expr::FnDef` arm                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Follows #3 (completed)            |
| 17  | `src/frontend/core/parser/pratt/led.rs`                                | `466`                                            | Retain (the point where the parameter list is recovered)—**the initial draft's “change to read Lambda directly as described in 5.5” was not done**: this item was not in 6.5.1's change list in the first place; its disposition is to be decided together with 6.8.2's declaration-driven checking mode                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                      | Retain                            |
| 18  | `src/frontend/core/types/mono.rs`                                      | `699-708`, `743-747`, `770-771`, `814`           | Remove 13 match arms (one per removed variant) (**completed: WBS 6.3.1, 2026-10-29**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Follows #1                        |
| 19  | `src/frontend/core/types/mono.rs`                                      | `620-642`                                        | Remove synonyms (capitalization aliases, `i64`-family abbreviations, `"()"`)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Convergence                       |
| 20  | `src/frontend/core/types/mono.rs`                                      | `627`                                            | Retain the `DateTime` alias (**completed: S11.1 (issue #513)—the alias was moved out, and the bare name reports E1003/E1002**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Retain                            |
| 21  | `src/frontend/core/types/lower.rs`                                     | New                                              | Move `From<Type> for MonoType` (currently at `mono.rs:692-830`) to the sole conversion point                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Addition                          |
| 22  | `src/frontend/core/lexer/state.rs`                                     | Keyword table                                    | Register `i64`/`int` and similar spellings as equivalent forms of `Int`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Convergence                       |
| 23  | `src/middle/core/ir.rs`                                                | Original `3` (now `7` as a private `use`)        | Remove `pub use ... ast::Type` (**completed: WBS 6.2.2, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Pure removal                      |
| 24  | `src/middle/core/ir.rs`                                                | `678`                                            | Keep `FunctionCode.params` as `Vec<MonoType>` (already so)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    | —                                 |
| 25  | `src/middle/core/bytecode.rs`                                          | `814`, `816`                                     | Change `BytecodeFunction.params` / `return_type` to `MonoType` (**completed: WBS 6.2.1, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Convergence                       |
| 26  | `src/middle/core/bytecode.rs`                                          | `856`                                            | Change `BytecodeModule.type_table` to `Vec<MonoType>` (**completed: WBS 6.2.1, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Convergence                       |
| 27  | `src/middle/core/bytecode.rs`                                          | `2346`                                           | Change the `type_table` conversion to `.collect()` (elements are already the same type)—the actual change was to **remove the conversion and transfer the values unchanged** (**completed: WBS 6.2.1, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           | Follows #26                       |
| 28  | `src/middle/core/bytecode.rs`                                          | Original `2352-2390` (**removed**)               | **Remove the entire `From<MonoType> for IrType` impl** (**completed: WBS 6.2.2, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Pure removal                      |
| 29  | `src/backends/interpreter/image.rs`                                    | `44`                                             | Change `type_table` to `Vec<MonoType>` (**completed: WBS 6.2.3, 2026-10-28**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Convergence                       |
| 30  | `src/middle/passes/mono/function.rs`                                   | `358`-`623` (8 locations)                        | Handle the `AstType::AssocType` arms according to the gate conclusion—**the conclusion was finalized and implemented: WBS 6.3.2 removed all 5 variants / 10 sites registered in 03 §2.2.2** (`Union`/`Option`/`Result`/`Sum`/`AssocType`, 2 each), and both bridges (`substitute_type_ast` / `substitute_type_in_ast`) were rewritten in the same batch                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | Completed (WBS 6.3.2, 2026-10-29) |
| 31  | `src/frontend/core/lexer/state.rs` / `tools/type-tables/` / `build.rs` | New / after `build.rs:19-37`                     | Type-table gates T1/T2 (the original T3 was removed by user ruling on 2026-10-30)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Gate                              |
| 32  | `spawn/placement.rs`                                                   | `122`                                            | Remove the `Expr::FnDef` arm                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Follows #3                        |
| 33  | `spawn/analysis.rs`                                                    | `912`                                            | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 34  | `formatter/handlers/expr.rs`                                           | `43`                                             | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 35  | `orchestrator.rs`                                                      | `1492`                                           | Same, but obtain the name from `Assign.target`                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                | Follows #3                        |
| 36  | `ir_gen.rs`                                                            | `4325`, `5097`                                   | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 37  | `typecheck/checker.rs`                                                 | `1642`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 38  | `typecheck/checker/semantic_tokens.rs`                                 | `1416`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 39  | `typecheck/inference/expressions.rs`                                   | `3374`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 40  | `typecheck/inference/existential.rs`                                   | `55`                                             | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 41  | `typecheck/passes/dead_code.rs`                                        | `305`                                            | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 42  | `typecheck/layers/ownership.rs`                                        | `1207`                                           | Same                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Follows #3                        |
| 43  | `typecheck/layers/termination.rs`                                      | `752`, `2303`                                    | Same + comment update                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         | Follows #3                        |
| 44  | `parser/tests/ast.rs`                                                  | `837-847`                                        | Remove the `Expr::FnDef` test (**completed: WBS 6.5.1, 2026-10-30**—the test case was not removed; it was rewritten as two Lambda-destructuring cases plus one end-to-end assertion)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          | Test                              |
| 45  | `typecheck/tests/checker.rs`                                           | `109-111`                                        | Rewrite as Lambda + Assign (**completed: WBS 6.5.1, 2026-10-30**)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             | Test                              |
| 46  | `types/tests/mono.rs`                                                  | `27-40`, `97`, `119-145`, `221`                  | Remove the lower assertions for 11 dead variants                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Test                              |
| 47  | `src/middle/passes/mono/function.rs`                                   | `507-529`                                        | Remove the `AstType::Int`/`Float`/`Bool`/`Char`/`Void`/`String`/`Bytes` branches from `mono_to_ast_type` and uniformly use `AstType::Name` + `mono.type_name()`. **Must be handled in the same batch as #1**—**the definition was corrected (completed: WBS 6.3.2, 2026-10-29)**: `mono.type_name()` is the lowercase internal name used for diagnostic display (`int64` / `void` / `string`), and after 6.1.2 removed the lowercase spellings it would become a `TypeRef`, **silently losing the type's identity**. The actual implementation therefore uses the newly added `MonoType::canonical_name()` (the strict inverse of `from_builtin_name`, with an explicit width) + structural reconstruction (`Generic` / `Ref` / `Fn`)                                                                                                         | Convergence                       |
| 48  | `src/frontend/core/parser/ast.rs`                                      | `891`, `930`                                     | Add `probe: &dyn TypeEnvProbe` to the `extract_generic_param_names` signature; remove the `typecheck::operator_interfaces::spec()` call and use `probe.is_constraint(name)`. Callers (including `parser/tests/ast.rs`) pass `&NullProbe` (**completed: WBS 6.4.3, 2026-10-29**—the landed signature is at `ast.rs:927`; production callers in `ir_gen.rs`'s 3 locations pass `SemanticProbe`, while the others pass `&NullProbe` / `&BuiltinProbe`)                                                                                                                                                                                                                                                                                                                                                                                           | Reverse dependency                |
| 49  | `src/frontend/core/parser/statements/declarations.rs`                  | `42-80`                                          | Remove this file's `name_used_as_type` and call the merged version in `ast.rs`; change the `is_predicate` short-circuit to read `NameKind::Predicate` (**completed: WBS 6.4.4, 2026-10-29**—the single merged implementation is at `ast.rs:848` and covers header detection + predicate short-circuiting + `Struct`/`NamedStruct` recursion)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  | Duplicate implementation          |
| 50  | `src/frontend/core/parser/ast.rs`                                      | `912`                                            | Connect the `CONST_PARAM_TYPES` decision through `NameKind::Builtin` (see 5.3) (**completed: WBS 6.4.5, 2026-10-29**—dual-source connection: `CONST_PARAM_TYPES.contains(name) && (kind_of == Builtin \|\| !knows_builtin_types())`; a probe that does not hold the builtin-name table falls back to the single-table criterion used before 6.4)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | Convergence                       |

> **The 6 rows completed by 6.2 (#23 / #25 / #26 / #27 / #28 / #29)**: WBS 6.2 (completed
> 2026-10-28) completed all six rows in one batch—four carriers changed to hold `MonoType`
> (`bytecode.rs:814`, `:816`, `:856`; `image.rs:44`), the lossy bridge `From<MonoType> for IrType`
> and the `ir::Type` re-export alias were removed, and decoding was changed to transfer values
> unchanged (`bytecode.rs:2315`, `:2316`, `:2346`). **The line numbers of these rows have been
> refreshed to the landed state** (the original anchors `812` / `814` / `854` / `2339` / `2352-2390`
> were pre-change locations). See the commit message for task 6.2 for measured figures and gate
> results.

> **The gates themselves must also be gated**: `tools/type-tables` and `code-tables` likewise need
> `mod` declarations wired in (the repository has already learned this lesson from 8 orphan test
> trees). Register the new crate in the root `Cargo.toml` when creating it.

### 6.4 Backward-Compatibility Strategy

**Constraint**: all 293 single-file `.yx` corpus files in `tests/yaoxiang/` + the multi-file corpus
layer established by P2 (`tests/yaoxiang-multifile/`) + `src/std/tests/*.yx` + the standard library
**must remain behaviorally unchanged** (identical diagnostic codes and messages, with ordering
normalized as needed).

| Risk                                                                   | Assessment                                                                                                                                                                                                                                                                                               | Mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| ---------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Source code uses type annotations such as `i64` / `int` / `f64`        | After normalization to `Int`, `from_builtin_name` recognizes only canonical names                                                                                                                                                                                                                        | **Measured** (end of 5.3): 0 noncanonical names in actual type positions → 6.1.2 directly removed 22 spellings and **did not introduce a lexer alias table**; the corpus diagnostic set remains unchanged                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| Source code uses `DateTime`                                            | The temporary compatibility alias was moved out of the builtin-name table by S11.1 (issue #513) (the alias arm was removed, and parsing now behaves as follows from `mono.rs:1123`: 15 names, no aliases), so it is not a builtin name                                                                   | The window has closed: before migration, `DateTime` was synonymous with `Int` and behavior was unchanged; after migration, a bare `DateTime` annotation becomes a `TypeRef` and reports E1003/E1002 (a category-D semantic change, approved by the user)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                            |
| `("()")` occurs in type position                                       | It is not a product of the `Name` form; it is the type spelling of `Void` (standard-library signature strings use `() -> Void`)                                                                                                                                                                          | **Retained**: `()` shares an arm with `Void` and is one of the finalized 15 names                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| `dump_bytecode` output changes                                         | The element type of `type_table` changes from `ir::Type` to `MonoType`, and the `{:?}` format differs                                                                                                                                                                                                    | **Permitted by C3** (07 specifies that `dump_bytecode` is compared only in the C1/C2 phases). However, the phase-2 output diff must be recorded for manual review                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Behavior changes after the lossy bridge is fixed                       | See 6.2                                                                                                                                                                                                                                                                                                  | Corpus differential testing + targeted `dump_bytecode` comparison                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| Type-substitution results change after `mono_to_ast_type` is rewritten | `function.rs:507-529` is the output path for monomorphized type substitution (`substitute_type_in_ast:532-537` converts the substituted `MonoType` back to `AstType`). After the variants are removed, taking the `_` arm changes a result such as `AstType::Int(64)` to `AstType::Name { name: "i64" }` | Targeted comparison in phase 3: select corpus files containing generic substitution and compare the monomorphized products' `type_name()` before and after the change. **Do not assume that `{:?}` output is equivalent.** **The definition was corrected (measured in phase 3)**: equality must not be judged using `type_name()`—it is the lowercase internal name used for diagnostic display, and comparing `type_name()` can only show that both are “int64,” not whether the canonical name is `Int64` or `i64`. Instead, judge by **canonical-name round trips** (`from_builtin_name` ↔ `MonoType::canonical_name()` as mutual inverses for every name) + structural comparison of the reconstructed products. WBS 6.3 measurement: the dumps and `.42` product MD5s for 4 generic-substitution programs are byte-for-byte identical to the pre-change state |
| `.yx` source itself                                                    | **No modifications**                                                                                                                                                                                                                                                                                     | This document does not require changes to any corpus or standard-library source file. This is a hard acceptance requirement                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                         |

**Hard acceptance conditions** (**definition revised on 2026-10-27, following decision ② from
2026-10-26**): `git diff --stat tests/yaoxiang tests/baselines src/std/` must be empty. **Directly
driven test files** under `tests/` may be modified when mechanically required by the change, but
each modification must record its **file / line count / rationale**, and **tests must not be deleted
or assertions weakened**. The original definition (`git diff --stat tests/ src/std/`) imposed a
zero-diff requirement on all of `tests/`; this revision **relaxes the requirement only one level for
directly driven test files**. The zero-diff requirements for the corpus layer (`tests/yaoxiang`),
baseline layer (`tests/baselines`), and standard library (`src/std/`) remain unchanged.
**Exception**: the 6.8.2 behavior-fix batch is handled in a separate round with a separate ruling.

## Implementation Highlights

The criteria uniformly use 07's **C3: identical diagnostic codes and messages (ordering may be
normalized)**. The following is this workstream's phase breakdown; see RFC-039 for the global
ordering across documents.

| Phase                                       | Content                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 | Acceptance criterion                                                                                                                                                                                                                                                                                                                                                                                                                                                                     | Rollback point                                                                                                                                                                                                                                                                                                                                                                          |
| ------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **0. Gates first**                          | Create `tools/type-tables` and implement T1/T2 (T3 landed in phase 0 and was later removed by user ruling on 2026-10-30). The first version of T1 **only reports and does not fail**. Take a full baseline on **unmodified** code                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       | The T1 report accurately lists the 13 **parser-forward zero-construction** variants (including the classification of `AssocType`: 0 forward / 2 AST→AST, with D8 unchanged), and **separately lists the reverse-bridge reconstruction sites from 2.2 and the AST→AST reconstruction sites from 2.2.2**; the 13 parser-forward zero-construction variants and the 1 globally zero-construction variant (`Enum` only) are reported separately; T2 is fully green or provides a repair list | No code changes; no rollback needed                                                                                                                                                                                                                                                                                                                                                     |
| **1. Name normalization**                   | **Completed (WBS 6.1.2, 2026-10-27)**: `from_builtin_name` (`mono.rs:839-886`) converged to 15 names + the temporary `DateTime` alias, removing 22 in-implementation spellings; the 7 lowercase copies in `add_builtin_types`, the `Uint` / `Int128` entries in the LSP list, and the `Uint` arm in `sizeof` were cleaned up in the same batch; **no lexer alias table was introduced** (measurement found 0 noncanonical names in the corpus). **Verify whether `classify_generic_params` uses `signature_params` or `Lambda.params`** (**verified: it uses the unfiltered original signature list; after 6.5.2 it is provided by `Type::fn_params_flat`; see 5.6**)                                                                                                                                                                                                                                                   | C3: every corpus diagnostic set is item-for-item identical to the phase-0 baseline                                                                                                                                                                                                                                                                                                                                                                                                       | Separate commit; can be reverted                                                                                                                                                                                                                                                                                                                                                        |
| **2. Bytecode type unification**            | **Completed (WBS 6.2, 2026-10-28)**: four carriers changed to hold `MonoType`—`BytecodeFunction.params` (`bytecode.rs:814`) and `return_type` (`:816`), `BytecodeModule.type_table` (`:856`), and `Image.type_table` (`image.rs:44`); removed the lossy bridge `From<MonoType> for IrType` (formerly `bytecode.rs:2352-2390`) and the `ir::Type` re-export alias (the `pub use` line formerly at the head of `ir.rs` was reduced to a private `use`; that private `use` was also removed by WBS 6.6.12); decoding now transfers values unchanged (`bytecode.rs:2315`, `:2316`, `:2346`), so the previous silent information loss in which 8 `MonoType` variants collapsed to `Void` no longer occurs                                                                                                                                                                                                                    | C3 + targeted `dump_bytecode` comparison (each row in the 6.2 table)—**measured fully green** (see the record in the commit message for task 6.2)                                                                                                                                                                                                                                                                                                                                        | Separate commit; can be reverted                                                                                                                                                                                                                                                                                                                                                        |
| **3. Dead-variant removal**                 | **Completed (WBS 6.3, 2026-10-29)**: removed 13 variants per the 5.2 table (`ast::Type` 26 → 13); removed match arms such as `mono.rs:699-708` and the `types.rs:836` fallback (changed to a let-else that explicitly returns `Type::Name{"()"}`); **handled `function.rs:507-529` (#47) and the 10 AST→AST sites (6.3.2) in the same batch**; synchronized `types/tests/mono.rs`. **#47's definition was corrected**: the original “uniformly use `AstType::Name` + `mono.type_name()`” became invalid after 6.1—`type_name()` is the lowercase internal name used for diagnostic display (`int64` / `void` / `string`), and after 6.1.2 removed lowercase spellings it would become a `TypeRef`, **silently losing the type's identity**. The actual implementation uses the newly added `MonoType::canonical_name()` (the strict inverse of `from_builtin_name`, with an explicit width) + structural reconstruction | C3 + fully green `cargo build` (exhaustive matches force all arms to be completed) + targeted generic-substitution comparison (last row of 6.4)—**measured fully green** (see the record in the commit message for task 6.3)                                                                                                                                                                                                                                                             | Separate commit; can be reverted                                                                                                                                                                                                                                                                                                                                                        |
| **4. Parser data flow**                     | **Completed (WBS 6.4, 2026-10-29)**: added `probe.rs` (`TypeEnvProbe` + `NullProbe` + `BuiltinProbe` + `NameKind`); changed `parser_state.rs` (adding the `probe` field and `probe()` / `kind_of()` accessors, with **all 40 construction sites wired** = 4 production + 36 test); removed the 2 parser-side `operator_interfaces::spec()` calls and changed the 1 middle-side and 1 driver-side location to use the narrow entry point `is_constraint_name` (#48); merged the two `name_used_as_type*` implementations into the single implementation at `ast.rs:848` (#49); connected `CONST_PARAM_TYPES` through `NameKind::Builtin` (#50). **Not done**: adding a `kind` field to `Type::Name` at `types.rs:162-165` (#10; fieldization conflicts with this batch's C3 scope), and changing the `types.rs:836` fallback to return an explicit error (#12, moved to 6.5)                                             | C3 + **new assertions**: `grep 'typecheck' src/frontend/core/parser/` must return 0—**both greps measured 0 hits** (`typecheck` / `operator_interfaces`); corpus 356/356, zero drift across 216 IR snapshots, and `cargo test --all` exited 0 (lib 2868 → 2875 passed, +7)                                                                                                                                                                                                               | Separate commit; can be reverted                                                                                                                                                                                                                                                                                                                                                        |
| **5. Dead AST variant and dedicated field** | **Completed (WBS 6.5.1 / 6.5.2 + merged 6.8.1, 2026-10-30)**: removed `Expr::FnDef` (baseline measured **25 locations / 16 files** = 1 definition + 15 production consumption sites + 3 test construction sites + 6 comments, of which 19 were code references); removed the parallel parameter tables from `Assign` / `TypeDefinition`; reshaped `Type::Fn.params` into `Vec<Param>` (names and types together) → the sole flattening entry point `Type::fn_params_flat`; retained `NamedParen` as a syntactic node, with the binder interpreted explicitly by the typechecker                                                                                                                                                                                                                                                                                                                                         | C3 + all **22 modules** in `tests/integration/` green (22 `.rs` files measured; the original figure of 18 was stale); formatter parameter-position output remains byte-for-byte identical (all 355 `.yx` corpus files compared byte-for-byte); corpus 356/356, zero drift across 216 IR snapshots; `#[test]` count within `src/` 2878 → 2883 (no tests removed)                                                                                                                          | Seven commits (2 removing variants + 3 reshaping representations/removing old representations + 2 fix rounds); **revert policy**: the commit that removes the variants can be reverted independently, but the test-migration commit must be reverted together with it (see “registration ①” in the commit message for task 6.5); see that commit message for measured figures and gates |
| **6. Gates become strict**                  | **Completed (6.6.2, user ruling 2A on 2026-10-30)**: T1 changed from a warning to `panic!`, and **T1.6 survey-baseline reconciliation was connected to the same failure path** (a construction-site count that differs from `SCOUT_BASELINE` fails the build); under decision 1A, `without_fn_param_names` was classified under the second category (returning the forward count to its frozen value); T4 was downgraded to a CI assertion                                                                                                                                                                                                                                                                                                                                                                                                                                                                              | `cargo build` **must fail** when a zero-construction variant is deliberately introduced; changing any `SCOUT_BASELINE` variant count by 1 **must also fail**—both mutations were measured with mechanically reversible patches (`scripts/dev/scratch.py trial`)                                                                                                                                                                                                                          | Separate commit                                                                                                                                                                                                                                                                                                                                                                         |

**Dependency order**: 0 → 1 → 2 → 3 → 4 → 5 → 6. **Phases 3 and 5 must follow phase 2**—before phase
2 lands, the bytecode-side reverse bridge A (`bytecode.rs`'s `From<MonoType> for IrType`) consumes
`IrType::String` / `IrType::Bytes`, so removing the variants first would break compilation. That
bridge was removed by 6.2.2. **The remaining rewrite surface when phase 3 removes the variants is
reverse bridge B** (`middle/passes/mono/function.rs`'s `mono_to_ast_type`, which still resolves
`String` / `Bytes` by name) and the three `ast::Type` carriers in `middle/core/ir.rs`. Phase 3's #47
must be handled in the same batch as #1; otherwise, `mono_to_ast_type` silently changes behavior.
**Phase 3 was completed on 2026-10-29 (WBS 6.3)**: reverse bridge B was changed to use
`canonical_name` + structural reconstruction; the three `ast::Type` carriers in `middle/core/ir.rs`
**were not changed**—6.3 only removed variants and did not change the IR shape (216 IR snapshots and
the 356-line corpus baseline had zero drift), and the carriers were actually handled by **6.6.11 /
6.6.12** (two zero-producer dead variants removed and `TypeDecl` replaced with an IR-native narrowed
carrier; `ir.rs` no longer imports `ast`). The original scheduling that “left this to phase 4” was
not fulfilled; this paragraph is authoritative.

**Downstream dependency**: this document's phases must all be complete before [04-ssa.md](04-ssa.md)
can begin. At that point, `BytecodeFunction.params`, `FunctionCode.params`, and `type_table` all
have the same element type, giving SSA type annotations a single landing point.

### Mandatory Verification for Each Phase

| Phase | Required action                                                                                                                                                                                                                                                                                                                                                                                                                                                                        |
| ----- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 0     | `cargo run --manifest-path tools/type-tables/Cargo.toml -- --report`; manually verify the T1 report (**including the reverse-bridge reconstruction breakdown**)                                                                                                                                                                                                                                                                                                                        |
| 1-5   | `cargo test`; full-corpus differential testing for `tests/yaoxiang/` (07's third layer); item-by-item comparison under C3                                                                                                                                                                                                                                                                                                                                                              |
| 2     | Additionally: construct one `.yx` sample for each variant in the 6.2 table and compare `dump_bytecode` before and after the change                                                                                                                                                                                                                                                                                                                                                     |
| 3     | Additionally: for corpus files containing generic substitution, compare the monomorphized products before and after the change—**the definition was corrected (measured in phase 3)**: `type_name()` is the lowercase internal name used for diagnostic display and is insufficient for equality; instead, use **canonical-name round trips** (`from_builtin_name` ↔ `MonoType::canonical_name()` as mutual inverses for every name) + structural comparison of reconstructed products |
| 4     | Additionally: `rg 'typecheck' src/frontend/core/parser/` returns 0                                                                                                                                                                                                                                                                                                                                                                                                                     |
| 6     | Additionally: deliberately write a zero-construction variant and confirm that `cargo build` fails (red → green)                                                                                                                                                                                                                                                                                                                                                                        |

## Key Decisions and Rationale

### Decisions

| Decision                                  | Resolution                                                                                                                                                                                                                                                               | Rationale                                                                                                                                                                                                                                                                                                      |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Target representation shape               | `Type` as the sole type structure + `MonoType` as the working representation; remove the `ir::Type` alias                                                                                                                                                                | The `ir::Type` alias (the `pub use` line formerly at the head of `ir.rs` before 6.2.2) directly caused the field-type mismatch between `BytecodeFunction.params` and `FunctionCode.params` (2.1). After the alias is removed, both field types are unified and the `From` bridge loses its reason for existing |
| Reject “unify everything into `MonoType`” | Not adopted                                                                                                                                                                                                                                                              | It would create an L2→L3 reverse dependency (violating RFC-039 layering) and require adding `Span` / `ConstExpr` back to `MonoType`. See the full argument in 5.1                                                                                                                                              |
| Do not remove `NamedParen`                | Retain it as a pure syntactic node and move binder semantics into the **typechecking layer** (`src/frontend/core/typecheck/checker/refinement.rs:421`; `sema/` is the target directory name under the D1 rename, while the current repository directory is `typecheck/`) | `ast.rs:518-532` records that removal would reintroduce a correctness defect that has already been fixed: `(r: P(m))` silently substitutes the undeclared `m` as the binder                                                                                                                                    |
| Directory rename                          | **Do it** (D1), as a move-only batch at the end of P5/P6; this document's paths use the pre-rename current state                                                                                                                                                         | Resolution of 2026-10-03 (ChenXu233); implementation approach supplemented on 2026-10-04                                                                                                                                                                                                                       |

### Rejected Alternatives

None of the four alternative approaches was adopted. **Retaining all three representations and
adding only a conversion layer** addresses none of the root causes; `ir::Type` would still not be an
independent type, and none of the dead variants, synonym table, or reverse dependencies would
disappear. **Generating the synonym table with a macro** treats a symptom rather than the
cause—after `Type::Int(usize)` is removed, the macro has no reason to exist, and consistency is
instead guaranteed by gate T2, whose behavior is more verifiable than macro expansion correctness.
**Removing only dead variants without unification** is the least expensive approach but leaves the
problem in place, with no gate to prevent the next person from adding another `Type::Int128(usize)`
and growing the same class of dead variants; if only one commit can be made, it should explicitly be
recorded as a subset of this approach and include the T1 gate. **Unifying everything into
`MonoType`** is addressed in 5.1.

### Benefits

- **Eliminates the maintenance burden at 19 locations**. `Expr::FnDef`'s 15 production consumers
  (including 3 exhaustive arms) + 3 test construction sites + 1 variant definition formed a
  never-executed parallel path; after removal, `ir_gen.rs` / `ownership.rs` / `termination.rs` each
  have one fewer branch.
- **Eliminates one diverged duplicate implementation**. The two copies of `name_used_as_type` (2.4)
  already differed in recursive handling of definition-body fields; after merging, only one remains.
- **After the lossy bridge disappears, `IrType::Void` is no longer a “valid type value.”** This is a
  prerequisite for 07's first-layer “type consistency” invariant to pass.
- **The gates make regression impossible**. T1 changes “adding a zero-construction variant” from
  silently passing to build failure—the repository's existing `build.rs` mechanism proves this
  approach is feasible.
- **No source-code changes**. The 293 `.yx` corpus files and the standard library require no
  modifications, which is the fundamental reason C3 can hold.

## Known Limitations and Risks

### Risks

- **Phase 2 may change behavior**. After the lossy bridge is fixed, the 8 `MonoType` variants expose
  their real types rather than `Void`. The direction is a fix, but code paths that depend on
  signature bytecode will change. This is the document's largest uncertainty.
- **The classification of `AssocType` depends on gate accuracy**. If T1 uses a line-level heuristic
  (`=>` counting) rather than `syn`, it may misclassify. This is why manual verification is
  mandatory in phase 0.
- **If T1 misses reverse bridges, the disposition table and gate contradict each other**. Section
  2.2 proves that 7 “dead variants” have production reconstruction points in reverse bridges. If T1
  does not separate construction-site directions, these 7 variants are classified as having
  construction sites and exempted from removal—the gate becomes an obstacle to the removal work
  rather than a safeguard. | **2. Removing `signature_params` carries semantic risk** (**verified
  and resolved: 6.5.2, 2026-10-30**). It carries the **unfiltered** parameter list, whereas
  `Lambda.params` is **filtered**. If `classify_generic_params` depended on the former, the
  refactoring would change generic-classification results. **Measured conclusion**:
  `classify_generic_params` / `extract_generic_param_names` need the unfiltered list; flattening
  `Type::Fn.params` and the old `signature_params` have the same source (the same `Param` nodes), so
  classification results are unchanged. The “use `Lambda.params`” approach would change behavior and
  was **not adopted** (corpus 356/356, snapshots 216, and `cargo test --all` fully green). | | **3.
  Phase 3 touches `middle/passes/mono/function.rs`**. Besides the 8 `AssocType` matches, `507-529`'s
  `mono_to_ast_type` is the output path for monomorphized type substitution, and rewriting it may
  change the substituted result's `type_name()` (last row of 6.4). |
- **Noncanonical type names in `.yx` corpus files may be nonzero**. If the corpus extensively used
  type annotations such as `i64` / `int`, directly removing synonyms in phase 1 would be infeasible
  and would have to fall back to moving them into a lexer alias table, reducing the scope of
  `from_builtin_name`'s convergence. (**Measured as 0**: the 6.0 survey is recorded at the end of
  5.3, so WBS 6.1.2 directly removed the aliases and did not take the alias-table route.)
- **The gate may initially be red** (**this risk was addressed in two steps**). If T1 shipped with
  immediate `panic!`, it would block compilation at once; therefore, 6.0.1 started with reporting
  only to establish a baseline, and 6.6.2 changed it to `panic!`. By the time it became strict, the
  baseline had been refreshed under the same definition to match all 13 rows; the current tree has 0
  zero-construction variants.

### Open Questions

> **All open questions formerly listed in this section have been adjudicated.** See the
> [RFC-039 decision registry](../../rfc/accepted/039-compiler-architecture.md) for each decision
> (D1-D64). **This document leaves no unresolved items.**

## See Also

### Parent and Peer Documents

- [RFC-039 Compiler Function Routing Directory Design (Master Blueprint)](../../rfc/accepted/039-compiler-architecture.md)
  — parent blueprint; four-layer model, criterion tiering, routing table C (3
  type-representation-related entries assigned to this document)
- [01-routing.md](01-routing.md) — feature routing tables A/B/C, dependency-direction rules, target
  directory structure
- [04-ssa.md](04-ssa.md) — SSA conversion; this document's prerequisite and downstream consumer
- [05-frontend-paradigm.md](05-frontend-paradigm.md) — frontend paradigm; convergence of the
  operator change surface
- [07-equivalence-oracle.md](07-equivalence-oracle.md) — C3 category definition, diagnostic-set
  comparison specification, type-consistency invariant of the first-layer IR validator

### Other RFCs

- [RFC-010 Unified Type Syntax](../../rfc/accepted/010-unified-type-syntax.md) — basis for the
  unified `Type::Generic` path
- [RFC-011 Generic Type System](../../rfc/accepted/011-generic-type-system.md) — generic mechanisms
  and type-level constructors (`If` / `Match`); **does not contain a builtin type-name list**, so it
  is not a gate comparison target (the original T3 was removed by user ruling on 2026-10-30; see
  5.7)
- [RFC-013 Error-Code Specification](../../rfc/accepted/013-error-code-specification.md) — example
  of a build-time gate
- [RFC-027 Compile-Time Evaluation and Types](../../rfc/accepted/027-compile-time-evaluation-types.md)
  — origins of `Type::NamedParen` and `Type::ConstExpr`

### Code Locations

> **Line anchors were refreshed to the 6.5 landed state** (2026-10-30); entries removed by preceding
> batches are retained and annotated with their removal batch.

- `src/frontend/core/parser/ast.rs:441-541` — `ast::Type` definition (**13 variants** after 6.3
  closure; the 26-variant-era range was 427-541)
- `src/frontend/core/parser/ast.rs:518-532` — evidence of the `Type::NamedParen` binder semantics
  and the defect its removal would reintroduce
- `src/frontend/core/parser/ast.rs:778`, `:985` — `Param` (names and types together) and
  `Type::fn_params_flat` (flattening entry point): the sole parameter representation after
  6.5.2/6.8.1
- (**Removed, WBS 6.6.12**) `src/frontend/core/parser/ast.rs`'s `Type::without_fn_param_names`:
  introduced by batch 6.5 as a printing-boundary convergence measure for “using `ast::Type` as the
  IR carrier”; after 6.6.12 replaced `FunctionBody::TypeDecl` with an IR-native narrowed carrier,
  the AST no longer enters the IR, the function lost its sole production call site, and it was
  removed (T1's `REBUILD_FUNCTIONS` / `SCOUT_BASELINE_CALIBER` lost the corresponding entry in the
  same batch)
- `src/frontend/core/typecheck/probe.rs` (since WBS 6.6.9)—`CONST_PARAM_TYPES`: the sole
  authoritative table of type names **acceptable as const generic parameters** (formerly in
  `parser/ast.rs` and the third copy of L3 knowledge; after the parser's closed set was cleared, it
  moved back to L3, and the parser asks only through `TypeEnvProbe::is_const_param_type`; see 5.4)
- `src/frontend/core/parser/ast.rs:1097` — `name_used_as_type`: the single merged implementation
  after 6.4 (the former `name_used_as_type_in` and the `declarations.rs` copy were merged)
- `src/frontend/core/parser/ast.rs:1178`, `:1275` — `extract_generic_param_names` and
  `classify_generic_params` (classified through the injected probe since 6.4)
- `src/frontend/core/parser/ast.rs:196-218`, `:222-228` — `ast::BinOp` / `ast::UnOp`
- `src/frontend/core/parser/statements/types.rs:162-165` — the parser represents all primitive types
  as `Type::Name`
- `src/frontend/core/parser/statements/types.rs:407-416` — `Result`/`Option` are not lowered into
  dedicated AST nodes
- `src/frontend/core/parser/statements/types.rs:823` — `extract_fn_type_info`: fallback for non-`Fn`
  forms (since 6.3, returns `Type::Name{"()"}`; the `Type::Void` variant has been removed)
- (**Removed, 6.4**) `src/frontend/core/parser/statements/declarations.rs:42-80` — the original
  `name_used_as_type`, merged into the single implementation in `ast.rs`
- `src/frontend/core/parser/statements/declarations.rs:441` — the former hardcoded `"Terminates"`
  and `typecheck::operator_interfaces::spec()` call (changed in 6.4 to use `ParserState::kind_of` /
  the injected probe; both literal references have disappeared, leaving only a comment)
- `src/frontend/core/parser/pratt/nud.rs:512` — expression position represented as an empty-body
  `Expr::Lambda`
- `src/frontend/core/parser/pratt/led.rs:431` — the `expr_to_params` arm that recovers the parameter
  list
- `src/frontend/core/types/mono.rs:1123` — the `from_builtin_name` builtin-name resolution table (15
  names, no aliases—`DateTime` was moved out by S11.1 (issue #513); finalized by WBS 6.1.2)
- `src/frontend/core/types/mono.rs:1216` — the `From<ast::Type> for MonoType` implementation (13
  match arms)
- `src/frontend/core/types/mono.rs:169` — the `MonoType` definition (approximately 22 variants)
- `src/frontend/core/types/const_data.rs:240`, `:327` — `const_data::BinOp` / `const_data::UnOp`
- `src/frontend/core/types/solver.rs:411` — `pub fn unify`
- `src/frontend/core/types/eval/const_eval.rs` — compile-time constant evaluation
- `src/frontend/core/types/eval/dependent_types.rs:478` — `check_structural_termination`
- (**Removed, 6.2.2**) `src/middle/core/ir.rs:3` — evidence that `ir::Type` was an alias of
  `ast::Type`
- `src/middle/core/bytecode.rs:809` (`BytecodeFunction`), `:814` / `:816` (`params` / `return_type`,
  holding `MonoType` since 6.2)
- (**Removed, 6.2.2**) `src/middle/core/bytecode.rs:2352-2390` — the lossy
  `From<MonoType> for IrType` bridge
- `src/middle/passes/codegen/bytecode.rs:32`, `:275-278` — `BytecodeFile::type_table` and the
  `Vec<MonoType>` fields of `FunctionCode`
- `src/middle/passes/mono/function.rs:458` — `mono_to_ast_type`: the reverse bridge after its 6.3
  rewrite (`canonical_name` + structural reconstruction)
- `src/backends/interpreter/image.rs:44` — the interpreter module's `type_table`
- `build.rs:33-51` — the build-time gate for the error-code registry (the model for the type-table
  gate)
- `build.rs:53-69` — consistency comparison with RFC-013's code table
- `tools/code-tables/Cargo.toml:15-16` — the gate crate depends only on `serde_json` (the root crate
  has no `syn`; introducing `syn` in `tools/type-tables` is the first exception)

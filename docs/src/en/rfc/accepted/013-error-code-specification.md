---
title: 'RFC 013: Error Code Specification'
status: 'Accepted'
author: 'Chen Xu'
created: '2026-02-02'
updated: '2026-09-03'
issue: '#125'
issues_impl:
  - '#125'
pr_impl:
  - '#7'
  - '#9'
  - '#29'
  - '#66'
---

# RFC 013: Error Code Specification

## Summary

This RFC proposes a specification for classifying error codes in the YaoXiang compiler. It uses a
flat numbering system similar to Rust, supports multiple languages through JSON resource files, and
provides error explanations through the `yaoxiang explain` command.

## Motivation

### Why do we need standardized error codes?

1. **User experience**: Users can quickly determine the type and severity of an error from its error
   code.
2. **Documentation organization**: Grouping errors by category makes it easier to write and maintain
   an error reference.
3. **Tool integration**: IDEs and LSPs can provide quick-fix suggestions and documentation links
   based on error codes.
4. **Internationalization**: Separating error messages from codes makes multilingual translation
   easier.

### Design Goals

- **Concise**: Flat numbering means users do not need to memorize complex classification rules.
- **Friendly**: Rust-like error message formats with help text and examples.
- **Extensible**: Resource-file-driven design makes it easy to add new errors and languages.
- **Tool-friendly**: The explain command and JSON output support IDE/LSP integration.

---

## Proposal

### Core Design: Flat Numbering System

Four-digit numeric identifiers are used, grouped by compilation phase:

```
Exxxx
││││
│││└── Serial number (000-999)
││└─── Compilation phase (0-9)
└───── Fixed prefix 'E'
```

### Phase Division

| Phase | Range | Description                 |
| ----- | ----- | --------------------------- |
| **0** | E0xxx | Lexical and syntax analysis |
| **1** | E1xxx | Type checking               |
| **2** | E2xxx | Semantic analysis           |
| **3** | E3xxx | Code generation             |
| **4** | E4xxx | Generics and traits         |
| **5** | E5xxx | Modules and imports         |
| **6** | E6xxx | Runtime errors              |
| **7** | E7xxx | I/O and system errors       |
| **8** | E8xxx | Internal compiler errors    |
| **9** | E9xxx | Reserved/experimental       |

### Error Category Enumeration

```rust
/// Error category
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    Lexer,      // E0xxx: Lexical and syntax analysis
    Parser,     // E0xxx: Parser errors
    TypeCheck,  // E1xxx: Type checking
    Semantic,   // E2xxx: Semantic analysis
    Generic,    // E4xxx: Generics and traits
    Module,     // E5xxx: Modules and imports
    Runtime,    // E6xxx: Runtime errors
    Io,         // E7xxx: I/O and system errors
    Internal,   // E8xxx: Internal compiler errors
}
```

### Error Code Definitions and Generic Builder

**Core principle**: Error code definitions are separated from display text.

- `ErrorCodeDefinition`: Error code metadata (code, category, template), excluding display text.
- `locales/*.json`: Display text for each language (title, message, help; error codes are nested
  objects).
- `DiagnosticBuilder`: A generic builder that replaces the trait-per-error design.

#### Error Code Definitions

```rust
// diagnostic/codes/mod.rs

use crate::util::span::Span;
use crate::util::diagnostic::{Diagnostic, Severity};

/// Error code definition (metadata only; display text is in the i18n file)
#[derive(Debug, Clone, Copy)]
pub struct ErrorCodeDefinition {
    pub code: &'static str,
    pub category: ErrorCategory,
    pub message_template: &'static str,  // Message template; supports {param} placeholders
}

/// Generic diagnostic builder
pub struct DiagnosticBuilder {
    code: &'static str,
    message_template: &'static str,
    params: Vec<(&'static str, String)>,
    span: Option<Span>,
}

impl DiagnosticBuilder {
    pub fn new(code: &'static str, template: &'static str) -> Self {
        Self {
            code,
            message_template: template,
            params: Vec::new(),
            span: None,
        }
    }

    /// Add a template parameter
    pub fn param(mut self, key: &'static str, value: impl Into<String>) -> Self {
        self.params.push((key, value.into()));
        self
    }

    /// Set the location
    pub fn at(mut self, span: Span) -> Self {
        self.span = Some(span);
        self
    }

    /// Build a Diagnostic (the template is rendered at compile time)
    pub fn build(&self, i18n: &I18nRegistry) -> Diagnostic {
        // Check that every {key} in the template has a corresponding parameter
        self.validate_params();

        let message = i18n.render(self.message_template, &self.params);
        let help = self.help(i18n);

        Diagnostic {
            severity: Severity::Error,
            code: self.code.to_string(),
            message,
            help,
            span: self.span,
            related: Vec::new(),
        }
    }
}
```

#### Convenience Method for Each Error Code

```rust
// diagnostic/codes/e1xxx.rs

impl ErrorCodeDefinition {
    /// E1001 Unknown variable
    pub fn unknown_variable(name: &str) -> DiagnosticBuilder {
        let def = Self::find("E1001").unwrap();
        DiagnosticBuilder::new(def.code, def.message_template)
            .param("name", name)
    }

    /// E1002 Type mismatch
    pub fn type_mismatch(expected: &str, found: &str) -> DiagnosticBuilder {
        let def = Self::find("E1002").unwrap();
        DiagnosticBuilder::new(def.code, def.message_template)
            .param("expected", expected)
            .param("found", found)
    }
}
```

#### Usage Example

```rust
// checking/mod.rs

use crate::util::diagnostic::codes::{ErrorCodeDefinition, E1001};

// Simplified form
return Err(E1001::unknown_variable(&var_name)
    .at(span)
    .build(&i18n_registry));

// Manual form
return Err(ErrorCodeDefinition::find("E1001")
    .builder()
    .param("name", var_name)
    .at(span)
    .build(&i18n_registry));
```

#### Error Code Definition Example

```rust
// diagnostic/codes/e1xxx.rs

pub static E1XXX: &[ErrorCodeDefinition] = &[
    ErrorCodeDefinition {
        code: "E1001",
        category: ErrorCategory::TypeCheck,
        message_template: "Unknown variable: '{name}'",
    },
    ErrorCodeDefinition {
        code: "E1002",
        category: ErrorCategory::TypeCheck,
        message_template: "Expected type '{expected}', found type '{found}'",
    },
    // ... Other error codes
];
```

#### Design Advantages

| Feature                   | Description                                                        |
| ------------------------- | ------------------------------------------------------------------ |
| **Single Builder**        | One generic `DiagnosticBuilder` serves every error code            |
| **Type Safety**           | Convenience methods ensure that parameters are supplied correctly  |
| **Self-documenting**      | `E1001::unknown_variable(name)` is immediately clear               |
| **Template Separation**   | Message templates are separated from code, easing i18n             |
| **Zero Runtime Overhead** | Compile-time rendering means AOT binaries require no lookup tables |

---

### Error Macro Simplification

#### error! Macro (Automatic Context Injection)

```rust
/// Macro that automatically obtains the span and i18n configuration at compile time
macro_rules! error {
    ($code:ident, $($key:ident = $value:expr),* $(,)?) => {
        $code()
            $(.$key($value))*
            .at(crate::util::span::Span::current())
            .build(crate::util::diagnostic::I18nRegistry::current())
    };
}

/// Usage: only pass the parameters; the span and i18n are injected automatically
return Err(error!(E1001, name = var_name));
return Err(error!(E1002, expected = "bool", found = cond_ty));
```

#### Manual Use of the Builder

```rust
// When manual control is needed
E1001::unknown_variable(&var_name)
    .at(my_span)           // Custom span
    .build(&custom_i18n)   // Custom i18n
```

---

## Detailed Design

### Error Code List

#### E0xxx: Lexical and Syntax Analysis

<!-- code-table:E0xxx start -->

| Code  | Description                 |
| ----- | --------------------------- |
| E0001 | Invalid character           |
| E0002 | Invalid numeric literal     |
| E0003 | Unterminated string         |
| E0004 | Invalid character literal   |
| E0010 | Expected token              |
| E0011 | Unexpected token            |
| E0012 | Invalid syntax              |
| E0013 | Mismatched parentheses      |
| E0014 | Missing semicolon           |
| E0016 | Expected expression         |
| E0018 | Keyword used as a name      |
| E0019 | Expression nesting too deep |

<!-- code-table:E0xxx end -->

#### E1xxx: Type Checking

<!-- code-table:E1xxx start -->

| Code  | Description                                                               |
| ----- | ------------------------------------------------------------------------- |
| E1001 | Unknown variable                                                          |
| E1002 | Type mismatch                                                             |
| E1003 | Unknown type                                                              |
| E1010 | Argument count mismatch                                                   |
| E1011 | Implementation formal parameter annotation does not match the declaration |
| E1012 | Return type mismatch                                                      |
| E1013 | Function not found                                                        |
| E1014 | Unknown named argument                                                    |
| E1015 | Duplicate argument specification                                          |
| E1020 | Unable to infer type                                                      |
| E1021 | Type inference conflict                                                   |
| E1030 | Incomplete pattern                                                        |
| E1031 | Unreachable pattern                                                       |
| E1032 | Duplicate pattern binding                                                 |
| E1033 | Inconsistent bindings in an or-pattern                                    |
| E1034 | Missing field in a struct pattern                                         |
| E1040 | Operation not supported                                                   |
| E1041 | Index out of bounds                                                       |
| E1042 | Field not found                                                           |
| E1043 | Module member not found                                                   |
| E1050 | Boolean operand required                                                  |
| E1051 | Logical NOT requires a boolean operand                                    |
| E1052 | Invalid dereference                                                       |
| E1053 | Field access on a non-struct                                              |
| E1054 | Conditional type mismatch                                                 |
| E1055 | Constraint in a non-generic context                                       |
| E1060 | Type parameter count mismatch                                             |
| E1061 | Unable to instantiate generic                                             |
| E1062 | const generic constraint failure                                          |
| E1064 | Invalid bound position index                                              |
| E1065 | Call of a non-function value                                              |
| E1071 | Type definitions are only allowed at module scope                         |
| E1081 | `?` may only be used in functions returning a propagation-capable type    |
| E1082 | `?` may only be used with types that implement Try                        |
| E1083 | The error type of `?` does not match                                      |
| E1090 | ✨ Unspeakable ✨                                                         |
| E1091 | Invalid generic metatype                                                  |
| E1092 | Illegal form of refinement type argument                                  |
| E1093 | Mismatched number of refinement arguments                                 |
| E1094 | Unused compile-time value parameter                                       |
| E1095 | Unknown interface                                                         |
| E1096 | Interface argument count mismatch                                         |
| E1097 | Interface member name conflict                                            |
| E1098 | Interface method not implemented                                          |
| E1099 | Interface method signature mismatch                                       |
| E1100 | Duplicate implementation of an interface method                           |
| E1101 | Type does not implement the interface                                     |
| E1102 | Loop control statement appears outside a loop                             |
| E1103 | Brackets cannot be used in type position                                  |
| E1104 | Interface implementation is not in the type's defining module             |
| E1105 | Variant constructor cannot be accessed as a field                         |
| E1106 | Constraint method dispatch failed                                         |
| E1107 | Ambiguous method overload                                                 |
| E1108 | Empty block fell into a container's expected slot                         |
| E1109 | return appears outside a function                                         |
| E1110 | Method binding is missing a signature annotation                          |
| E1111 | Argument occupies a duplicate position or has an illegal order            |
| E1112 | Implementation formal parameter count exceeds the declaration             |
| E1113 | Compile-time value parameter is missing compile-time evidence             |
| E1114 | witness field cannot be read as a value                                   |
| E1115 | witness-bearing record is immutable                                       |
| E1116 | A bare name conflicts with exports from multiple standard library units   |

<!-- code-table:E1xxx end -->

> **RFC-011b association (note dated 2026-09-22)**:
> [RFC-011b: Operator Overloading](011b-operator-overloading.md) Three areas in this section will be
> involved when the implementation lands—① the wording of `E1081` and `E1082` will remove “Result”
> (`?` will instead be determined according to the `Try` interface, no longer bound to a specific
> type name), and will be synchronized during phase 2 according to the “three-way consistency”
> process in this document (codes/*.rs ↔ locales ↔ code table); ② rejection diagnostics for an unmet
> `Equal` precondition (linear token) will reuse the `E1101` (type does not implement the interface)
> family; ③ after phase 1 wiring, `Struct == Struct` will change from the `E6007` runtime error to
> compile-time evaluation, reducing the set of `E6007` triggers. The registered wording in the table
> will remain unchanged until the implementation lands.

#### E2xxx: Semantic Analysis

<!-- code-table:E2xxx start -->

| Code  | Description                              |
| ----- | ---------------------------------------- |
| E2001 | Scope error                              |
| E2002 | Duplicate definition                     |
| E2003 | Ownership error                          |
| E2010 | Assignment to an immutable value         |
| E2011 | Use of an uninitialized variable         |
| E2012 | Mutability conflict                      |
| E2013 | Variable shadowing                       |
| E2014 | Use of a moved value                     |
| E2016 | Immutable assignment                     |
| E2018 | Mutable/immutable borrow conflict        |
| E2019 | Double free                              |
| E2020 | Use after free                           |
| E2027 | unsafe dereference                       |
| E2029 | Reference cycle within spawn             |
| E2030 | Refinement type constraint violation     |
| E2031 | Refinement constraint cannot be proved   |
| E2090 | Invalid signature                        |
| E2091 | Unknown type in a signature              |
| E2092 | Signature missing an arrow               |
| E2093 | Duplicate parameter name                 |
| E2094 | Generic parameter shadowing              |
| E2095 | Parameter name shadows a generic         |
| E2096 | Signature contains a bare container type |

<!-- code-table:E2xxx end -->

> Reserved-code note (inventory dated 2026-09-14, #251 release wording): E2019 (double free), E2020
> (use after free), E2027 (unsafe dereference), and E2029 (ref cycle within spawn) have completed
> registration and are anchored by unit tests, but there is currently no reachable yx source surface
> (explicit drop statements, Ptr dereference grammar, or a spawn ref cycle construction path). The
> claim of complete semantic correctness does not cover these four codes; treat them as “reserved”
> until the implementation is completed.

#### E3xxx: Code Generation

<!-- code-table:E3xxx start -->

| Code  | Description                                        |
| ----- | -------------------------------------------------- |
| E3004 | Unsupported iterator                               |
| E3005 | IR generation error                                |
| E3006 | Unresolved variable                                |
| E3007 | Top-level binding initializer must be a constant   |
| E3008 | Unsupported match pattern                          |
| E3014 | Register overflow                                  |
| E3017 | Invalid operand (code generation)                  |
| E3018 | Monomorphization instantiation failed              |
| E3019 | Top-level binding cycle dependency                 |
| E3020 | Missing program entry point                        |
| E3021 | Entry point is not a function                      |
| E3022 | Entry-point main signature does not match          |
| E3023 | Executable statements are not allowed at top level |
| E3024 | Project configuration is unreadable                |

<!-- code-table:E3xxx end -->

#### E4xxx: Generics and Traits

<!-- code-table:E4xxx start -->

| Code  | Description                                     |
| ----- | ----------------------------------------------- |
| E4001 | Generic constraint violation                    |
| E4002 | Trait not found                                 |
| E4003 | Missing trait implementation                    |
| E4004 | Conflicting trait implementations               |
| E4005 | Associated type not found                       |
| E4010 | Constant division by zero                       |
| E4011 | Constant overflow                               |
| E4012 | Constant recursion too deep                     |
| E4014 | Constant evaluation failed                      |
| E4018 | Refinement predicate violation                  |
| E4019 | Type equality does not hold                     |
| E4020 | Proof function required                         |
| E4021 | Loop termination cannot be automatically proved |
| E4022 | Measure does not hold                           |
| E4023 | Cannot prove within the kernel                  |

<!-- code-table:E4xxx end -->

> E4006/E8004 currently have no emission points (reserved codes): the Sized constraint and
> optimization error path await implementation and should be wired to their actual trigger surfaces
> when implemented.

#### E4023: General “Unable to Prove”

> **Status: Registered (2026-11-13)**. This section documents the code semantics and division of
> responsibility; the code has been emitted along the general `Unproven` path, and the four
> mechanical registration surfaces were submitted in the same batch.

- **Code**: `E4023`
- **Category (face)**: `Generic` (E4xxx, generics and proof surface), in the same family as `E4021`
  and `E4022`.
- **Semantics**: A general “unable to prove” condition. It is emitted when a proof cannot be
  constructed within the resource budget; it is not bound to a specific proposition shape.
- **Template**: `Unable to prove: {proposition} ({reason})`
- **Parameters**: `proposition` (renderable text for an unsolved proposition) and `reason`
  (capability boundary / budget exhausted / contains an unbound symbol name).
- **Location**: Non-exempt—the source location is provided by the emission point; if a determination
  point truly has no location, use the default location and document the reason in an implementation
  comment.
- **Division of responsibility with E2031**: `E2031` is specific to refinement constraints, is
  emitted through the refinement channel, and carries a real location. Its message contains the name
  of the assigned variable and the constraint. `E4023` is the general fallback for `Unproven` at
  equality and other obligation points, and carries the proposition and reason. The two codes must
  not replace each other: a missing proof for a refinement constraint still reports E2031, while an
  equality or other obligation that cannot be decided reports E4023.
- **Boundary with existing codes**: `E4019` (type equality does not hold) corresponds to
  `Disproved`; `E4023` corresponds to `Unproven`. `E4014` (constant evaluation failed) corresponds
  to a deterministic failure in closed-term evaluation and is not used for “not proved within the
  resource budget.”
- **Mechanical registration surfaces (completed)**: the `define_codes!` entry in
  `src/util/diagnostic/codes/e4xxx.rs` → the templates and parameters in the six `locales/` language
  files → the E4xxx code table in this document (regenerated by the error-code documentation
  generator) → the generated page under `docs/src/reference/error-code/`. All four surfaces were
  submitted in the same batch.

#### E5xxx: Modules and Imports

<!-- code-table:E5xxx start -->

| Code  | Description          |
| ----- | -------------------- |
| E5001 | Module not found     |
| E5002 | Import error         |
| E5003 | Export not found     |
| E5004 | Circular dependency  |
| E5005 | Invalid module path  |
| E5006 | Duplicate import     |
| E5007 | Module export        |
| E5008 | Import name conflict |

<!-- code-table:E5xxx end -->

#### E6xxx: Runtime Errors

<!-- code-table:E6xxx start -->

| Code  | Description                   |
| ----- | ----------------------------- |
| E6001 | Division by zero              |
| E6003 | Array index out of bounds     |
| E6004 | Stack overflow                |
| E6005 | Assertion failed              |
| E6006 | Function not found (runtime)  |
| E6007 | Runtime error                 |
| E6008 | Key does not exist            |
| E6009 | Invalid Range step            |
| E6010 | Integer parsing failed        |
| E6011 | Floating-point parsing failed |
| E6012 | Invalid code point            |
| E6013 | JSON parsing failed           |

<!-- code-table:E6xxx end -->

**E6xxx code-space semantics**: This family includes only trigger surfaces that genuinely exist at
runtime—YaoXiang uses value semantics, so there are no null pointers, heap allocation failures, or
type conversion concepts, and runtime overflow paths are not detected either. E6002 is unused; E6003
is Runtime index out of bounds; E6005 is Assertion failed (the actual path of `std.assert`); E6006
is Function not found; E6007 is the generic Runtime error (the common landing point for unmapped
`ExecutorError` variants).

#### E7xxx: I/O and System Errors

<!-- code-table:E7xxx start -->

| Code  | Description       |
| ----- | ----------------- |
| E7001 | File not found    |
| E7002 | Permission denied |
| E7003 | I/O error         |
| E7004 | Network error     |

<!-- code-table:E7xxx end -->

#### E8xxx: Internal Compiler Errors

<!-- code-table:E8xxx start -->

| Code  | Description             |
| ----- | ----------------------- |
| E8001 | Internal compiler error |
| E8002 | Unexpected panic        |
| E8003 | Compiler phase error    |

<!-- code-table:E8xxx end -->

#### W1xxx: Warning Codes

<!-- code-table:W1xxx start -->

| Code  | Description                                  |
| ----- | -------------------------------------------- |
| W1001 | Unused private function                      |
| W1002 | Unused private type                          |
| W1003 | Unused import                                |
| W1004 | Unused private variable                      |
| W1005 | Unused private method                        |
| W1006 | Local module shadows a dependency package    |
| W1007 | Module import cycle                          |
| W1063 | const generic constraint cannot be evaluated |
| W1080 | Compile-time proof degraded                  |
| W1081 | Termination obligation not decided           |
| W1082 | Ownership analysis degraded                  |
| W1090 | Obligation produced but has no consumer      |

<!-- code-table:W1xxx end -->

> W code-space rules: Isomorphic to E codes and grouped by phase (W + the phase-thousand segment);
> W1xxx = warnings in the type-checking phase.
>
> **Dead-code semantics (RFC-029f role semantics + RFC-029g)**: W1001/W1002/W1004/W1005 report
> **top-level bindings and type definitions that are never referenced**—they are reported if they
> are never referenced during the intra-file reachability analysis starting from `main`; methods
> (W1005) are matched by their short names at call sites. The sole exemption is the
> **package-internal reference pool** (RFC-029f: a name referenced by any file in the project is
> considered live—cross-file consumers are not visible in this file, so under-reporting is
> preferred).
>
> **Implementation correction (2026-10-08, RFC-029g)**: The original text in this section was “`pub`
> definitions are external interfaces and are never reported (#321 final decision B)”. The `pub`
> keyword has been removed, and modifiers no longer provide any exemption. The former role-based
> exemption policy (Bin immediately reportable / Internal tightened in phase two / Lib absolutely
> exempt) has been consolidated into the single condition of whether a package-internal reference
> pool is provided. See [029g](029g-remove-pub-and-auto-bind.md) for the behavior changes.
>
> **Unused imports (W1003)**: Detected by typecheck's use elaboration (pass2 registers imported
> local names; a hit at an expression resolution or type annotation location counts as used),
> covering both whole imports (`use std.io` → module alias) and named imports
> (`use std.io.{print}`).
>
> **Emission channel**: W-code diagnostics are marked `Severity::Warning` by default by the builder
> based on the W prefix (an explicit setting takes precedence), and are collected and presented
> along the same path as errors (rendered with the `warning[W####]` prefix), but they do not block
> compilation or affect a successful exit code. `yaoxiang check --deny-warnings` promotes warnings
> to failures (exits with a non-zero code when warnings exist), for use in strict CI mode. Per-code
> suppression (such as allow attributes) is a future extension.
>
> **Decoupling code families and emission levels (W1090 promoted to E, user decision dated
> 2026-10-13)**: **A code-number prefix determines only its numbering category, not its emission
> level**—the level is determined by the explicit `severity` at the diagnostic construction point
> (the `E` prefix defaults to Error, the `W` prefix defaults to Warning, and an explicit setting
> takes precedence). Accordingly, `W1090` (an obligation was produced but has no consumer) **retains
> its W-family code number** (no new E code is added: two codes for the same fact would constitute
> parallel representations), but its **emission level is error**: when triggered, it contributes to
> `error_count`, is rendered as `error[W1090]`, and changes the exit code (the **terminal state** of
> obligation settlement; this is a class D breaking change under semantic-correction routing and has
> been faithfully recorded in 01-architecture §义务账本). A healthy program emits nothing (no diagnostic
> is reported when every obligation has a delivery marker), so this promotion affects the build
> result only when a phase-contract defect actually occurs.

### Message Quality Specification

> This section was introduced by the message single-track and quality revision (2026-09-03). It is
> enforced in CI by `scripts/audit_diagnostics.py`.

1. **Single message track**: All user-visible diagnostic messages must be rendered through an
   authoritative registry convenience method and locale templates; the code passes only structured
   parameters. Directly constructing native values such as `Diagnostic::error(...)` is prohibited
   because this bypasses code validation and i18n.
2. **Code validity**: Unregistered codes and pseudo-codes such as `E_INTERNAL` are prohibited. Every
   code literal used at a call site must already be defined in the registry. Internal errors must
   consistently use E8001 (`internal_error`).
3. **Type display**: A type's Display representation must distinguish its pre- and
   post-instantiation forms (`Expected 'Container', found 'Container'` is ambiguous when using bare
   names).
4. **Isolation of solver internal state**: Solver intermediate states such as TypeVar (with Display
   form `t<N>`) must not appear in user-visible messages. Test anchor:
   `test_type_error_message_no_solver_typevar_leak`.
5. **E8xxx boundary**: E8xxx is reserved exclusively for internal compiler consistency errors
   (ICEs). E8001 must not be used as a fallback for user-fixable errors; ICE messages must include
   instructions for producing a minimal reproduction.

---

### Runtime Error Values and Code Integration

> This section was introduced by the revision adding codes to runtime Error values (2026-09-03). The
> E6xxx/E7xxx semantic space carries two channels simultaneously, with the same code space but
> different presentation channels.

#### Two Channels

| Channel                         | Carrier                                                         | Presentation                                                      |
| ------------------------------- | --------------------------------------------------------------- | ----------------------------------------------------------------- |
| Compiler/CLI diagnostic channel | Host-level hard errors such as `ExecutorError`                  | stderr `error[E####]:` (E6003/E6005/E6007 already wired)          |
| In-program error value channel  | The `Error` Err carrier of the std library's `Result(T, Error)` | A language value consumed through match/comparison by the program |

#### Error Structure (Since v0.8, Breaking Change)

```
Error { code: String, message: String }
```

- `code` reuses the E6xxx/E7xxx numbers defined by this specification, in string form such as
  `"E6008"`.
- **Stable contract**: The semantics of an allocated code do not change across versions; an
  allocated code is never reused for different semantics after deletion (as demonstrated by E6002).
- **Consumption surface**: Programmatic determination relies solely on comparisons such as
  `e.code == "E6xxx"`; `yaoxiang explain E6xxx` connects to the documentation; toolchains (LSP /
  DAP, see RFC-034) use the code as the exceptionId.
- **Accessors**: `std.result.code(e)` / `std.result.message(e)`.
- **User-defined errors**: The E in `Result(T, E)` is a generic parameter. Carefully modeled errors
  should use user-defined types; the std `Error` type is merely a convenient fallback carrier, and
  its code system does not constrain user-defined E types.

#### Code Allocation Rules

1. Runtime error value codes share the E6xxx/E7xxx space with compiler diagnostic codes. New codes
   are allocated according to **actual trigger surfaces**, without reserving codes for hypothetical
   scenarios.
2. Register before use: A new code must enter the authoritative registry and pass three-way
   consistency validation (codes/*.rs ↔ locales ↔ the code table in this document) before it can be
   emitted. The registration source for runtime error value codes is the `RUNTIME_ERROR_CODES` table
   in `src/std/result.rs` (subject to the same `build.rs` build-time gate and `tools/code-tables`
   validation as diagnostic codes).
3. E7xxx is reserved for std.io / std.net error values (currently empty and activated when io/net
   become Result-based).
4. Emission points: std modules construct Error values through `error_new(code, message)`; the
   consumer side retrieves the Err carrier through `std.result.unwrap_err` and reads the fields
   through `std.result.code/message`.

#### Evolution Path (Line C, Not Implemented)

Once exhaustive pattern matching (RFC-010b) lands, `Error` may be upgraded to
`{ kind: ErrorKind, message: String }`, with `code` becoming a property derived from kind (the
variant definition is the code registry). The stable contract for `code` in this section remains
unchanged during the evolution period; this upgrade is a separate decision and does not constitute a
commitment in this section.

---

### Multilingual Resource Files

#### Resource File Format

```json
// locales/en.json
{
  "E1001": {
    "title": "Unknown variable",
    "message": "Referenced variable is not defined",
    "template": "Unknown variable: '{name}'",
    "help": "Check if the variable name is spelled correctly, or define it first",
    "example": "x = 100;",
    "error_output": "error[E1001]: Unknown variable: 'x'\n  --> example.yx:1:1\n   |\n 1 | print(x)\n   | ^ unknown variable 'x'"
  },
  "E1002": {
    "title": "Type mismatch",
    "message": "Expected type does not match actual type",
    "template": "Expected type '{expected}', found type '{found}'",
    "help": "Use the correct type or add a type conversion",
    "example": "x: Int = \"hello\";",
    "error_output": "error[E1002]: Type mismatch\n  --> example.yx:1:12\n   |\n 1 | x: Int = \"hello\";\n   |            ^ expected 'Int', found 'String'"
  }
}
```

```json
// locales/zh.json
{
  "E1001": {
    "title": "未知变量",
    "message": "引用的变量未定义",
    "template": "未知变量：'{name}'",
    "help": "检查变量名是否拼写正确，或先定义它",
    "example": "x = 100;",
    "error_output": "error[E1001]: 未知变量：'x'\n  --> example.yx:1:1\n   |\n 1 | print(x)\n   | ^ 未知变量 'x'"
  },
  "E1002": {
    "title": "类型不匹配",
    "message": "期望类型与实际类型不匹配",
    "template": "期望类型 '{expected}'，实际类型 '{found}'",
    "help": "使用正确的类型或添加类型转换",
    "example": "x: Int = \"hello\";",
    "error_output": "error[E1002]: 类型不匹配\n  --> example.yx:1:12\n   |\n 1 | x: Int = \"hello\";\n   |            ^ 期望 'Int'，找到 'String'"
  }
}
```

#### I18nRegistry Implementation

```rust
// locales/*.json (error code objects)

/// Registry of i18n display text (loaded from JSON at compile time, with zero lookup overhead at runtime)
pub struct I18nRegistry {
    /// Titles
    titles: HashMap<&'static str, &'static str>,
    /// Descriptions
    messages: HashMap<&'static str, &'static str>,
    /// Help text
    helps: HashMap<&'static str, &'static str>,
    /// Example code
    examples: HashMap<&'static str, &'static str>,
    /// Error output examples
    error_outputs: HashMap<&'static str, &'static str>,
}

/// Information about a single error code
#[derive(Clone, Copy)]
pub struct ErrorInfo<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub help: &'a str,
    pub example: Option<&'a str>,
    pub error_output: Option<&'a str>,
}

impl I18nRegistry {
    /// Get the registry for a language code
    pub fn new(lang: &str) -> Self {
        match lang {
            "zh" => Self::zh(),
            _ => Self::en(),
        }
    }

    /// Get error information
    pub fn get_info(&self, code: &str) -> Option<ErrorInfo<'_>> {
        Some(ErrorInfo {
            title: self.titles.get(code)?,
            message: self.messages.get(code)?,
            help: self.helps.get(code)?,
            example: self.examples.get(code).copied(),
            error_output: self.error_outputs.get(code).copied(),
        })
    }

    /// Render a template (performed at compile time, with zero runtime overhead)
    pub fn render(&self, template: &'static str, params: &[(&str, String)]) -> String {
        let mut result = String::with_capacity(template.len() + 64);
        let mut chars = template.chars().peekable();

        while let Some(c) = chars.next() {
            if c == '{' {
                let mut key = String::new();
                while let Some(&c) = chars.peek() {
                    if c == '}' {
                        chars.next();
                        if let Some((_, value)) = params.iter().find(|(k, _)| k == &key) {
                            result.push_str(value);
                        } else {
                            result.push_str(&format!("{{{}}}", key));
                        }
                        break;
                    }
                    key.push(c);
                    chars.next();
                }
            } else {
                result.push(c);
            }
        }
        result
    }
}
```

#### Template Placeholders

##### Predefined Placeholders (Common)

| Placeholder  | Purpose                                            | Example                             |
| ------------ | -------------------------------------------------- | ----------------------------------- |
| `{name}`     | Identifiers such as variable, type, or trait names | `Unknown variable: '{name}'`        |
| `{expected}` | Expected type                                      | `Expected type '{expected}'`        |
| `{found}`    | Actual/found type                                  | `, found type '{found}'`            |
| `{method}`   | Method name                                        | `Method {method} is not a function` |
| `{trait}`    | Trait name                                         | `Cannot find trait: {trait}`        |
| `{path}`     | Module path                                        | `Invalid path: {path}`              |
| `{ty}`       | Type expression                                    | `Invalid type: {ty}`                |
| `{message}`  | Internal error message                             | `Internal error: {message}`         |

##### Arbitrary Key Support

**params supports arbitrary keys and is not limited to the predefined ones.** Callers may pass any
`key`:

```rust
// Use an arbitrary key
E1001::unknown_variable(&var_name)
    .param("location", "global scope")
    .param("hint", "try declaring it first")
    .at(span)
    .build(&i18n);

// Template definition
"Unknown variable: '{name}' at {location}. {hint}"
```

> **Note**: Not every error code uses placeholders. Some error codes, such as E0001, use static
> messages and require no parameters.

#### Language Priority

```
1. yaoxiang.toml [language.default]
2. ~/.yaoxiang/yaoxiang.toml [language.default]
3. Default: en
```

### yaoxiang.toml Configuration

#### Project-Level Configuration

```toml
# yaoxiang.toml
[project]
name = "my-project"
version = "0.1.0"

[language]
# Language for error messages; options: en, zh, ja, ...
default = "zh"
```

#### User-Level Configuration

```toml
# ~/.yaoxiang/yaoxiang.toml
[language]
default = "zh"
```

#### Compile-Time Language Selection

```
1. 读取项目级 yaoxiang.toml 的 language.default
2. 若未配置，读取用户级 ~/.yaoxiang/yaoxiang.toml
3. 若都未配置，默认使用 "en"
4. 编译器根据选择的语言创建 I18nRegistry（一次）
5. 所有错误使用该 I18nRegistry 渲染消息
```

#### Key to Zero Lookup Overhead

**Rendering occurs while compiling the user's project, not at runtime.**

```
┌─────────────────────────────────────────────────────────────────────────┐
│  阶段 1: Rust 编译 YaoXiang 编译器                                      │
│                                                                           │
│  JSON 打包进编译器二进制                                                 │
│  目的：explain 指令能直接读取 i18n 数据                                  │
└─────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────┐
│  阶段 2: YaoXiang 编译用户项目（渲染发生在这里）                          │
│                                                                           │
│  error! 宏调用时：                                                       │
│  1. 读取 yaoxiang.toml 获取语言偏好                                      │
│  2. 从编译器二进制加载对应语言的 i18n JSON                                │
│  3. 模板 + 参数 → render() → "Unknown variable: 'x'"                    │
│  4. Diagnostic.message = 已渲染的字符串                                   │
│                                                                           │
│  AOT 二进制直接存储最终字符串，无模板，无查表                            │
└─────────────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────────────┐
│  阶段 3: 用户程序运行时                                                  │
│                                                                           │
│  println!("{}", diagnostic.message)                                      │
│  // Output the final string directly, with no lookups                    │
└─────────────────────────────────────────────────────────────────────────┘
```

| Component                    | Responsibility                       | Rendering time                     |
| ---------------------------- | ------------------------------------ | ---------------------------------- |
| `I18nRegistry`               | Provides templates and display text  | While compiling the user's project |
| `DiagnosticBuilder.render()` | Template + parameters → final string | While compiling the user's project |
| `Diagnostic.message`         | Rendered string                      | Stores the final result            |
| AOT binary                   | Contains the final string            | Used directly at runtime           |

---

### Error Message Format

Error messages use the following format:

```
error[E####]: <简短描述>
  --> <文件>:<行>:<列>
   <行> | <代码片段>
          ^^^<高亮>
```

#### Complete Example

```
error[E1001]: Unknown variable: x
  --> src/main.yx:5:12
   5 |   print(x)
          ^
          help: Did you mean to define it?
```

---

### Severity Levels

Error severity is managed through the `DiagnosticLevel` enumeration, which is decoupled from
error-code numbering:

```rust
pub enum DiagnosticLevel {
    Error,    // Compilation fails
    Warning,  // Does not affect compilation, but fixing it is recommended
    Note,     // Additional information
    Help,     // Suggested fix
}
```

| Level   | Prefix            | Description                 |
| ------- | ----------------- | --------------------------- |
| Error   | `error[E####]:`   | Causes compilation to fail  |
| Warning | `warning[E####]:` | Does not affect compilation |
| Note    | `note[E####]:`    | Additional information      |
| Help    | `help[E####]:`    | Suggested fix               |

---

### `yaoxiang explain` Command

#### Command Syntax

```bash
yaoxiang explain <ERROR_CODE> [OPTIONS]
```

#### Options

| Option          | Description                                        |
| --------------- | -------------------------------------------------- |
| `--lang <code>` | Specify the language (en-US, zh-CN; default en-US) |
| `--json`        | JSON-format output (for IDE/LSP integration)       |
| `--json-pretty` | Formatted JSON output                              |
| `--examples`    | Show only example code                             |
| `--help`        | Show help information                              |

#### Usage Examples

```bash
# Default English
$ yaoxiang explain E1001
error[E1001]: Unknown variable: {name}
  --> <file>:<line>:<col>

Help: Did you mean to define it?

Example:
  let {name} = value;

# Chinese output
$ yaoxiang explain E1001 --lang zh
error[E1001]: 未知变量: {name}
  --> <file>:<line>:<col>

帮助: 你是否想要定义它？

示例:
  let {name} = value;

# JSON output (LSP integration)
$ yaoxiang explain E1001 --json
{
  "code": "E1001",
  "message": "Unknown variable: {name}",
  "help": "Did you mean to define it?",
  "examples": ["let {name} = value;"],
  "language": "en-US"
}
```

#### JSON Output Format

```json
{
  "code": "E1001",
  "message": "Unknown variable: {name}",
  "help": "Did you mean to define it?",
  "examples": ["let {name} = value;"],
  "language": "en-US"
}
```

---

### Backward Compatibility

Because this RFC designs the error-code system from scratch, there are no backward-compatibility
issues.

**Future migration strategy** (for reference by later versions):

1. Maintain a mapping from old error codes to new error codes.
2. Display both old and new codes during the migration period.
3. Provide a deprecation schedule.

---

## Implementation Strategy

### Phase One: Error Code Infrastructure

1. Create the `src/diagnostics/` directory structure.
2. Implement the `ErrorCode` enum.
3. Implement `Diagnostic` and `DiagnosticLevel`.
4. Create the resource-file directory and sample JSON files.

### Phase Two: explain Command

1. Implement the `yaoxiang explain` CLI command.
2. Support the `--lang` and `--json` options.
3. Integrate resource-file loading.
4. Implement parameter template rendering.

### Phase Three: Compile-Time Integration

1. Update all error-reporting sites to use the new system.
2. Implement message-template parameter injection.
3. Add language-priority logic.
4. Add unit-test coverage.

### Phase Four: IDE/LSP Integration

1. Integrate the explain JSON output with the LSP server.
2. Display error-code links in IDEs.
3. Show error explanations on hover.
4. Provide quick-fix suggestions.

---

## Appendix

### Complete Error Code Quick Reference

| Range | Category                    |
| ----- | --------------------------- |
| E0xxx | Lexical and syntax analysis |
| E1xxx | Type checking               |
| E2xxx | Semantic analysis           |
| E3xxx | Code generation             |
| E4xxx | Generics and traits         |
| E5xxx | Modules and imports         |
| E6xxx | Runtime errors              |
| E7xxx | I/O and system errors       |
| E8xxx | Internal compiler errors    |
| E9xxx | Reserved                    |

### Supported Languages

| Code  | Language           | Status  |
| ----- | ------------------ | ------- |
| en-US | English (US)       | Default |
| zh-CN | Simplified Chinese | Planned |

### Error Message Example Comparison

```
# English (en-US)
error[E1001]: Unknown variable: x
  --> src/main.yx:5:12
   5 |   print(x)
          ^
          help: Did you mean to define it?

# Chinese (zh-CN)
error[E1001]: 未知变量: x
  --> src/main.yx:5:12
   5 |   print(x)
          ^
          帮助: 你是否想要定义它？
```

## References

- [Rust Compiler Error Index](https://doc.rust-lang.org/error_codes/error-index.html)
- [GCC Error Message Format](https://gcc.gnu.org/onlinedocs/gcc-13.1.0/gcc/Warning-Options.html)
- [Clang Diagnostic Format](https://clang.llvm.org/diagnostics.html)
- [Language Server Protocol](https://microsoft.github.io/language-server-protocol/)

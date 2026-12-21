---
title: 'RFC 012: F-String Template Strings'
status: 'Accepted'
author: 'Chen Xu'
created: '2025-01-27'
updated: '2026-10-02'
issue: '#124'
---

# RFC 012: F-String Template Strings

## Abstract

Add the f-string template string feature to the YaoXiang language, supporting variable
interpolation, expression evaluation, and formatted output. f-strings use Python-style syntax (the
`f"..."` prefix), embed expressions in strings using the `{expression}` syntax, and are converted at
compile time into efficient string operations.

> **Note**: The f-string syntax and behavior remain consistent with Python. For the exact
> specification, see the
> [official Python documentation](https://docs.python.org/3/tutorial/inputoutput.html#formatted-string-literals).

## Motivation

### Why is this feature needed?

The current method of concatenating strings in YaoXiang is rather cumbersome:

```yaoxiang
# Current approach: concatenate with +
name = "Alice"
age = 30
message = "Hello ".concat(name).concat(", age: ").concat(age.to_string())
print(message)

# Alternatively, use the format function
message2 = format("Hello {}, age: {}", name, age)
```

### Current Problems

1. **Poor readability**: String concatenation and formatting require multiple calls, making the code
   verbose
2. **Error-prone**: Manual type conversions make it easy to overlook `.to_string()`
3. **Performance concerns**: Repeated string concatenation may affect performance
4. **Insufficient expressiveness**: Complex expressions cannot be embedded intuitively in strings

## Proposal

### Core Design

Introduce f-strings as a new string literal prefix, supporting:

- **Variable interpolation**: `f"Hello {name}"`
- **Expression evaluation**: `f"Sum: {x + y}"`
- **Format specifiers**: `f"Pi: {pi:.2f}"`
- **Type safety**: Compile-time checking of expression types

### Examples

```yaoxiang
# Basic interpolation
name = "Alice"
greeting = f"Hello {name}"  # "Hello Alice"

# Expression interpolation
x = 10
y = 20
result = f"Sum: {x + y}"    # "Sum: 30"

# Format specifier
pi = 3.14159
formatted = f"Pi: {pi:.2f}"  # "Pi: 3.14"

# Complex expression
items = [1, 2, 3]
s = f"Count: {len(items)}, sum: {sum(items)}"  # "Count: 3, sum: 6"

# Object method invocation
user = User("Bob", 25)
bio = f"Name: {user.name}, age: {user.get_age()}"
```

### Syntax Changes

| Before                       | After               |
| ---------------------------- | ------------------- |
| `"Hello ".concat(name)`      | `f"Hello {name}"`   |
| `format("Value: {}", value)` | `f"Value: {value}"` |
| `format("Pi: {:.2f}", pi)`   | `f"Pi: {pi:.2f}"`   |

### Syntax Specification

```
FStringLiteral       ::= 'f' '"' FStringContent* '"'
                       | 'f' '"""' FStringContent* '"""'
FStringContent       ::= FStringChar | EscapeSequence | BraceEscape | FStringInterpolation
FStringInterpolation ::= '{' Expression (':' FormatSpec)? '}'
BraceEscape          ::= '{{' | '}}'
FormatSpec           ::= [[fill] align] [sign] ['#'] ['0'] [width] ['.' precision] [type]
fill                 ::= <任意非 '}' 字符>
align                ::= '<' | '>' | '^'
sign                 ::= '+' | '-' | ' '
width                ::= digit+
precision            ::= digit+
type                 ::= 'b' | 'c' | 'd' | 'e' | 'E' | 'f' | 'F' | 'g' | 'G' | 'n' | 'o' | 's' | 'x' | 'X' | '%'
```

- **Escape protocol**: Backslash escapes (`\n`, `\u{...}`, etc.) are decoded by the lexer; brace
  escapes <code v-pre>{{</code> / <code v-pre>}}</code> are preserved verbatim in the raw content
  and restored to literal `{` / `}` by the parser when segmenting the string. The two are handled
  separately to avoid an "escaped `{` being treated again as the start of an interpolation".
- **Multiline strings**: `f"""..."""` is structurally identical to a regular `"""` multiline string.
  Newlines are part of the content, and the string ends at the first `"""`. Triple quotes inside an
  interpolation are not supported, consistent with regular multiline strings; split the expression
  where necessary.
- **Format specifiers**: See the complete specification in the
  [Python Format Specification Mini-Language](https://docs.python.org/3/library/string.html#format-specification-mini-language).
  The BNF in this RFC is a subset of it. `n` provides locale-aware numeric display and is currently
  locale-neutral, equivalent to `d` / the default.

### Capability Support Matrix

| Capability                                                   | Status             | Description                                                                                 |
| ------------------------------------------------------------ | ------------------ | ------------------------------------------------------------------------------------------- |
| Variable / expression interpolation                          | ✅ Implemented     | Converted at compile time to `std.string.format` calls or constant-folded                   |
| Literal <code v-pre>{{</code> / <code v-pre>}}</code> braces | ✅ Implemented     | #402: The lexer preserves the raw content; the parser restores it                           |
| `f"""` multiline templates                                   | ✅ Implemented     | #402: Newlines are content, and `"""` terminates the template                               |
| Format specifiers (width / precision / type)                 | ✅ Implemented     | #402: `std.string.format` formats typed values; invalid specifiers report errors at runtime |
| Nesting triple quotes of the same kind inside interpolation  | ❌ Not supported   | Consistent with regular `"""` strings, `"""` is always the terminator                       |
| Compile-time format validation for interpolation expressions | ❌ Not implemented | Invalid types currently report errors at runtime; compile-time checking is deferred         |

## Detailed Design

### Parsing

The compiler recognizes `f`-prefixed string literals during lexing and parses expressions inside
braces along with optional format specifiers.

### Conversion Strategy

At compile time, f-strings are converted into efficient string operations:

**Simple interpolation**:

```yaoxiang
f"Hello {name}"
```

Is converted to:

```yaoxiang
"Hello ".concat(name.to_string())
```

**Expression interpolation**:

```yaoxiang
f"Sum: {x + y}"
```

Is converted to:

```yaoxiang
"Sum: ".concat((x + y).to_string())
```

**Format specifier**:

```yaoxiang
f"Pi: {pi:.2f}"
```

Is converted to:

```yaoxiang
format("Pi: {:.2f}", pi)
```

**Multiple interpolations**:

```yaoxiang
f"Hello {name}, you are {age} years old"
```

Is converted to:

```yaoxiang
"Hello ".concat(name.to_string()).concat(", you are ").concat(age.to_string()).concat(" years old")
```

### Type System Impact

- Interpolated expressions must implement the `Stringable` interface, which is implemented
  automatically for primitive types and strings
- Format specifiers require the corresponding formatting support for the type
- The compiler checks that the expression type matches the formatting rules

### Compiler Changes

| Component | Change                                                               |
| --------- | -------------------------------------------------------------------- |
| lexer     | Recognize the f prefix and parse interpolation syntax within strings |
| parser    | Add the FStringLiteral syntax node                                   |
| typecheck | Check interpolation expression types and validate formatting rules   |
| codegen   | Generate string concatenation or formatting call code                |

### Backward Compatibility

- ✅ Fully backward compatible
- Existing string literals `"..."` remain unchanged
- f-strings are new syntax and do not affect existing code

## Trade-offs

### Advantages

1. **Concise syntax**: Reduces boilerplate code and improves readability
2. **Type safety**: Compile-time checks reduce runtime errors
3. **Performance optimization**: The compiler can optimize string concatenation
4. **Strong expressiveness**: Supports arbitrary expressions and formatting
5. **Low learning curve**: Consistent with the Python ecosystem

### Disadvantages

1. **Compiler complexity**: Requires new parsing and conversion logic
2. **Syntax ambiguity**: Must be distinguished from the existing string syntax
3. **Debugging challenges**: The compiled code has a different structure from the source code

## Alternatives

| Alternative                            | Why it was not selected                         |
| -------------------------------------- | ----------------------------------------------- |
| Supporting variable interpolation only | Cannot meet complex formatting requirements     |
| Using a functional style `format(...)` | The syntax is not concise enough                |
| Deferring until v2.0                   | Users have a clear need for string conveniences |
| Using backticks or another prefix      | Inconsistent with the Python ecosystem          |

## Implementation Strategy

### Phases

1. **Phase 1 (v0.9) — ✅ Delivered**:
   - Basic f-string syntax support
   - Variable and simple expression interpolation
   - Primitive type conversion

2. **Phase 2 (v1.0) — ✅ Delivered (#402)**:
   - Format specifier support (width / precision / type; invalid specifiers report errors at
     runtime)
   - Complex expression interpolation
   - <code v-pre>{{</code> / <code v-pre>}}</code> escaping and `f"""` multiline templates

3. **Phase 3 (v1.1)**:
   - Enhanced debugging information
   - Improved error messages
   - Compile-time format validation for interpolation expressions

### Dependencies

- No external dependencies
- Requires basic support from the type system
- Requires basic string library functionality

### Risks

1. **Performance risk**: Multiple interpolations may create an excessive number of string objects
   - **Mitigation**: The compiler optimizes the merging of adjacent string constants
2. **Type-checking complexity**: Type checking for format specifiers
   - **Mitigation**: Reference the Python implementation and use simple, straightforward checks
3. **Syntax ambiguity**: Nested use of `{` and `}`
   - **Mitigation**: Define clear syntax rules and restrict nesting

## Open Questions

- [x] Should escaped braces be supported? Consistent with Python: use double braces to represent a
      single brace, where
      <code v-pre>{{</code> represents <code v-pre>{</code> and <code v-pre>}}</code> represents
      <code v-pre>}</code>
- [x] Should custom formatting functions be supported? Consistent with Python: support custom
      formatting behavior for a type through the `__format__` method
- [x] What is the complete specification for format specifiers? Consistent with Python; see the BNF
      above
- [x] What is the specific strategy for performance optimization? Consistent with Python: runtime
      concatenation, with no special optimization required
- [x] What are the best practices for error diagnostics? Consistent with Python: display the
      original f-string content and position when reporting an error

## Appendix

### Appendix A: Format Specifier Reference

| Type                | Specifier | Example         | Output         |
| ------------------- | --------- | --------------- | -------------- |
| Integer             | `d`       | `f"{42:d}"`     | "42"           |
| Floating point      | `f`       | `f"{3.14:.2f}"` | "3.14"         |
| Scientific notation | `e`       | `f"{1000:e}"`   | "1.000000e+03" |
| String              | `s`       | `f"{name:s}"`   | "Alice"        |
| Hexadecimal         | `x`       | `f"{255:x}"`    | "ff"           |

### Appendix B: Usage Examples

```yaoxiang
# Logging
log(level: String, msg: String, count: Int) = () => {
    timestamp = get_timestamp()
    print(f"[{timestamp}] {level}: {msg} (count: {count})")
}

# JSON construction
json = "{\n    \"name\": \"".concat(user.name).concat("\",\n    \"age\": ")
    .concat(user.age.to_string()).concat(",\n    \"email\": \"")
    .concat(user.email).concat("\"\n}")

# SQL query construction (note the risk of SQL injection)
query = f"SELECT * FROM users WHERE age > {min_age} AND status = '{status}'"

# Debug information
debug_info = f"Point({x:.2f}, {y:.2f}) at {timestamp}"

# Conditional formatting
status_msg = if is_active {
    f"User {name} is active"
} else {
    f"User {name} is inactive"
}
```

---

## References

- [Python f-strings](https://docs.python.org/3/tutorial/inputoutput.html#formatted-string-literals)
- [Rust format! macro](https://doc.rust-lang.org/std/macro.format.html)
- [JavaScript template literals](https://developer.mozilla.org/en-US/docs/Web/JavaScript/Reference/Template_literals)
- [C# interpolated strings](https://docs.microsoft.com/en-us/dotnet/csharp/language-reference/tokens/interpolated)

---

## Lifecycle and Final Destination

RFCs transition through the following states:

```
┌─────────────┐
│   草案      │  ← 作者创建
└──────┬──────┘
       │
       ▼
┌─────────────┐
│  审核中     │  ← 社区讨论
└──────┬──────┘
       │
       ├──────────────────┐
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│  已接受     │    │  已拒绝     │
└──────┬──────┘    └──────┬──────┘
       │                  │
       ▼                  ▼
┌─────────────┐    ┌─────────────┐
│   accepted/ │    │    rfc/     │
│ (正式设计)  │    │ (保留原位)  │
└─────────────┘    └─────────────┘
```

---
title: 'RFC-019: Type-Level Homoiconicity (Typed Homoiconicity) - Syntax Is Type'
status: 'Deprecated'
author: 'Chenxu'
created: '2026-02-20'
updated: '2026-10-02'
---

# RFC-019: Type-Level Homoiconicity (Typed Homoiconicity) - Syntax Is Type

> **⚠️ Stop-loss decision (2026-10-02)**: This RFC was created on 2026-02-20, and the body states a
> stop-loss line of "abandon it if there is no progress for 6 months", i.e., it expired on
> 2026-08-20. At expiration, the success criteria had **not** been met (successfully running the
> complete parse → compile → run cycle for at least one user-defined keyword), and the last
> substantive change was made on 2026-06-05 (there was only one site-wide formatting pass on
> 2026-07-28 thereafter). Archived according to the stop-loss line: the status was changed to
> "Deprecated", and the file was moved to `rfc/deprecated/`, where it is retained for historical
> reference only.
>
> **⚠️ Permanent experimental declaration**: This is an **exploratory experiment** intended to
> verify the feasibility of the language-design concept of "syntax is type." **This RFC will never
> be merged** and will not enter the dev/main branch, regardless of the outcome. The experimental
> branch will be abandoned or archived when it is complete.
>
> - **Experimental goal**: Verify the implementation difficulty and potential value of type-level
>   homoiconicity
> - **Stop-loss line**: Abandon it if there is no progress for 6 months
> - **Success criteria**: Successfully run at least one user-defined keyword through the complete
>   parse → compile → run cycle
>
> **Merging into the main branch is not guaranteed**, and this proposal may be rejected or abandoned
> for various reasons in the future. Do not use this feature in production environments.
>
> **⚠️ Positioning note**: This RFC is a thought experiment in language design and does not provide
> an engineering solution. For a practical extensible parser pattern, see Rust `syn::Parse` or
> Haskell `parsec`.

---

## Summary

This RFC proposes a radical language-design experiment: **making the language's syntactic structure
itself part of its type system**.

The core idea comes from Lisp's "code is data" (homoiconicity), but is realized through a **static
type system**:

- The syntax tree (AST) is a type
- Keywords are predefined instances of types
- Users can extend the language's syntax by defining types

This means: the language itself becomes composable, extensible "building blocks."

---

## Motivation

### Why Conduct This Experiment?

1. **Pursuit of unification**: Eliminate "keyword" as a special syntactic element, making everything
   types and functions
2. **Language extensibility**: Users can define new syntactic structures just as they define
   functions
3. **Type-safe macros**: Traditional macros (text substitution) are dangerous, whereas type-level
   homoiconicity can provide compile-time checks
4. **Learning purpose**: Gain a deep understanding of the essence of language design

### Relationship to Lisp

Lisp had already implemented "code is data":

```lisp
; Lisp code itself is an S-expression
(if (> x 0) "positive" "negative")
```

The difference in this experiment is: **the idea is reinforced with a static type system**.

---

## Proposal

### Core Concepts

#### 1. Syntax Tree as a Type (AST as Type)

```yaoxiang
// Syntax tree nodes are all types
If: Type = { condition: Expr, then: Block, else: Block }
While: Type = { condition: Expr, body: Block }
Return: Type = { value: Expr }
Block: Type = { statements: Array[Expr] }
Let: Type = { name: String, value: Expr, body: Expr }
Function: Type = { params: Array[Param], body: Expr }
Call: Type = { func: Expr, args: Array[Expr] }

// Basic types
Literal: Type = { value: Int }
StringLiteral: Type = { value: String }
Variable: Type = { name: String }
```

#### 2. Keywords = Functions That Process Types

```yaoxiang
// The evaluator is a function that processes these types
eval_if: (node: If, env: Env) -> Value = ...
eval_while: (node: While, env: Env) -> Value = ...
eval_return: (node: Return, env: Env) -> Value = ...
eval_block: (node: Block, env: Env) -> Value = ...

// The compiler can also be a function
compile_if: (node: If, ctx: CompileContext) -> IR = ...
compile_while: (node: While, ctx: CompileContext) -> IR = ...
```

#### 3. Types Carry Parsing Rules (Core Innovation)

This is the key to the experiment: **types not only describe data, but also carry rules for how to
parse code**.

```yaoxiang
// Syntax rule type
SyntaxRule: Type = {
    // How to parse code for this type
    parse: (token_stream: TokenStream) -> (Self, remaining_tokens)

    // How to compile/evaluate instances of the type
    compile: (node: Self, ctx: CompileContext) -> IR
    eval: (node: Self, env: Env) -> Value
}

// Syntax rule for the IF type
IF: SyntaxRule = {
    // Parse "if (cond) { then } else { else }"
    parse: (tokens: TokenStream) -> (If, remaining) = {
        consume("if")
        cond = parse_expression(tokens)
        consume("{")
        then_block = parse_block(tokens)
        consume("}")
        consume("else")
        consume("{")
        else_block = parse_block(tokens)
        consume("}")
        return If(cond, then_block, else_block), tokens
    }

    eval: (node: If, env: Env) -> Value = {
        if eval(node.condition, env) != 0 {
            return eval(node.then, env)
        } else {
            return eval(node.else, env)
        }
    }
}
```

#### 4. User-Defined Syntax Extensions

Users can define their own "keywords":

```yaoxiang
// Define a new syntactic structure: unless
Unless: SyntaxRule = {
    parse: (tokens: TokenStream) -> (If, remaining) = {
        consume("unless")
        cond = parse_expression(tokens)
        consume("{")
        body = parse_block(tokens)
        consume("}")
        // unless is equivalent to if (!cond) { body }
        return If(Not(cond), body, Block([])), tokens
    }
}

// Use
unless x > 0 {
    print("x is not positive")
}

// Expands to
if !(x > 0) {
    print("x is not positive")
}
```

### Examples

#### Complete Example: Custom Loop Syntax

```yaoxiang
// Define a "times" loop: n.times { ... } runs n times
TimesLoop: SyntaxRule = {
    parse: (tokens: TokenStream) -> (While, remaining) = {
        receiver = parse_expression(tokens)  // Get the number
        consume(".times")
        consume("{")
        body = parse_block(tokens)
        consume("}")
        // Convert to a while loop
        counter_var = gensym("i")
        return While(
            Less(Variable(counter_var), receiver),
            Block([
                body,
                Assign(counter_var, Add(Variable(counter_var), Literal(1)))
            ])
        ), tokens
    }
}

// Use
5.times {
    print("Hello!")
}

// Expands to
i = 0
while i < 5 {
    print("Hello!")
    i = i + 1
}
```

#### Example: Pattern-Matching Syntax

```yaoxiang
// User-defined pattern matching
Match: SyntaxRule = {
    parse: (tokens: TokenStream) -> (MatchNode, remaining) = {
        subject = parse_expression(tokens)
        consume("{")
        cases = []
        while !check("}") {
            pattern = parse_pattern(tokens)
            consume("=>")
            body = parse_expression(tokens)
            cases.push((pattern, body))
        }
        consume("}")
        return MatchNode(subject, cases), tokens
    }
}

// Use
match x {
    0 => "zero",
    1 => "one",
    n if n > 10 => "big",
    _ => "other"
}
```

---

## Detailed Design

### System Architecture

```
┌─────────────────────────────────────────────────────┐
│                    源代码                            │
└─────────────────┬───────────────────────────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────────────┐
│              语法解析器 (Parser)                     │
│  - 识别关键字                                        │
│  - 找到对应的 SyntaxRule 类型                        │
│  - 调用类型的 parse 方法                             │
└─────────────────┬───────────────────────────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────────────┐
│              AST (类型实例)                          │
│  If, While, Match, TimesLoop...                     │
└─────────────────┬───────────────────────────────────┘
                  │
                  ▼
┌─────────────────────────────────────────────────────┐
│              编译器/解释器                           │
│  - 调用类型的 compile/eval 方法                      │
│  - 生成目标代码或执行                                │
└─────────────────────────────────────────────────────┘
```

### Key Technical Challenges

#### 1. Functionalizing Control Flow

Problem: `if` needs to evaluate only one branch, so an ordinary function call cannot be used.

Solution: Pass in a thunk (lazy evaluation)

```yaoxiang
// Internal representation after compilation
If: Type = {
    condition: Expr,
    then: () -> Value,  // thunk, lazy evaluation
    else: () -> Value
}
```

#### 2. Non-Local Returns from return

Problem: `return` needs to jump out of multiple levels of functions.

Solution:

- Option A: Compile-time CPS transformation
- Option B: Use the Result/Either monad
- Option C: Restrict the scope of `return`

#### 3. Syntax Ambiguity

Problem: How to distinguish whether `if(x > 0) { 1 }` is a function call or a keyword?

Solution:

- Keywords use special syntax (such as `if ... { } else { }`)
- Or use constraints from the type system

#### 4. Infinite Recursion

Problem: Users may define self-referential syntax rules.

Solution: Detect circular dependencies at compile time

---

## Relationship with Existing Systems

### Relationship with RFC-010 (Unified Type Syntax)

RFC-010 implemented the unified syntax `name: type = value`; this RFC extends it:

| RFC-010                                                      | This RFC                                 |
| ------------------------------------------------------------ | ---------------------------------------- |
| Variables, functions, and types are all `name: type = value` | Keywords are also `name: type = value`   |
| Types are values                                             | Syntax rules are also values             |
| `Type` is a meta type                                        | `SyntaxRule` is the meta type for syntax |

### Comparison with Lisp/Macros

| Feature             | Lisp macros              | This experiment           |
| ------------------- | ------------------------ | ------------------------- |
| Code representation | S-expression (list)      | Type instance             |
| Extension approach  | defmacro                 | Define a SyntaxRule type  |
| Type safety         | Weak (text substitution) | Strong (type checking)    |
| Parsing time        | Runtime/compile time     | Compile time              |
| IDE support         | Weak                     | Strong (type information) |

---

## Branch Plan

### Experimental Branch

```
分支名: exp/typed-homoiconicity
从 dev 分支创建
```

**Important**:

- This is an **experimental branch** and will not be merged into dev frequently
- It may remain independently developed for a long time
- **Merging into main is not guaranteed**
- If the experiment fails, the branch will be abandoned

### Development Phases

> **⚠️ Experimental time limit: 6 months**

| Phase   | Goal                                                            | Expected time | Notes                                                   |
| ------- | --------------------------------------------------------------- | ------------- | ------------------------------------------------------- |
| Phase 1 | Proof of concept: implement AST types using the existing syntax | 2 weeks       |                                                         |
| Phase 2 | Implement the basic evaluator                                   | 2 weeks       | Key challenge: if/return control flow                   |
| Phase 3 | Implement parsing rules for SyntaxRule types                    | 3 weeks       |                                                         |
| Phase 4 | User-defined syntax extensions                                  | 3 weeks       | Core goal: successfully run at least one custom keyword |
| Phase 5 | Optimization and documentation                                  | 2 weeks       | End of experiment                                       |

**Timeout handling**: If Phase 2 (control-flow implementation) makes no progress for more than 4
weeks, abandonment should be considered.

---

## Trade-offs

### Advantages

- **Ultimate unification**: Eliminate the boundary between keywords and ordinary code
- **Extensible language**: Users can define their own syntax
- **Type safety**: Safer than traditional macros
- **Learning value**: Deeply understand the essence of the language

### Disadvantages

- **Complex implementation**: Requires major changes to the compiler
- **Performance concerns**: Runtime interpretation may be slow
- **Steep learning curve**: Abstract concepts that require understanding the type system
- **Questionable practicality**: May be overengineering

### Risks

- The experiment may fail, leaving no practical use case
- Implementation difficulty may exceed expectations
- May conflict with existing features

---

## Open Questions

- [ ] How should syntax conflicts be handled (conflicts between user-defined rules and built-ins)?
- [ ] What is the performance optimization strategy?
- [ ] Is a syntax import/export mechanism needed?
- [ ] How should it integrate with the existing module system?

---

## Appendix

### Glossary

| Term              | Definition                                             |
| ----------------- | ------------------------------------------------------ |
| Homoiconicity     | Code and data use the same representation              |
| Syntax tree (AST) | Abstract syntax tree representation of a program       |
| SyntaxRule        | A type that carries syntax parsing rules               |
| Thunk             | A function wrapper for lazy evaluation                 |
| CPS               | Continuation Passing Style, continuation-passing style |

### References

- [Lisp Wiki: Homoiconicity](https://en.wikipedia.org/wiki/Homoiconicity)
- [Julia Metaprogramming](https://docs.julialang.org/en/v1/manual/metaprogramming/)
- [Rust Procedural Macros](https://doc.rust-lang.org/book/ch19-06-macros.html)

---

## Lifecycle and Destination

```
┌─────────────┐
│   草案      │  ← 当前状态
└──────┬──────┘
       │
       ▼
       ⚠️ 永久实验性分支 (exp/typed-homoiconicity)

       可能的结果：
       ├─► 成功验证 → 归档，永不合并
       ├─► 失败 → 废弃分支
       └─► 超时 → 放弃并废弃

       ⚠️ 无论何种结果，本 RFC 永不合并
```

> **⚠️ Important reminder**: This is an exploratory experiment and **will never be merged**. Do not
> depend on this feature in production code.

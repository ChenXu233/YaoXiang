# We Hid `'a` Inside the Compiler

_—An honest note on YaoXiang's ownership model_

---

How long did it take you to truly understand the following Rust code the first time you saw it?

```rust
struct Parser<'a> {
    input: &'a str,
    pos: usize,
}

impl<'a> Parser<'a> {
    fn advance(&mut self) -> &'a str {
        let start = self.pos;
        self.pos += 1;
        &self.input[start..self.pos]
    }
}
```

Three `'a`s. One on the struct and two in the `impl` block. They all express the same thing:
`Parser` cannot outlive the `input` it borrows. That's correct. Rust's safety is built on this
mechanism.

But when we write code like this, a thought often comes to mind: **Can't the compiler handle this
itself?** Rust's answer is “no”—at least not without changing the borrowing model.

**This article is not “YaoXiang solves the problem.” It is “YaoXiang is trying another route—hide
`'a` inside the compiler and let the compiler write it for you. How far we have come, and what hard
problems remain unsolved.”**

---

## Why Rust Needs `'a`

Rust's `&T` and `&mut T` are pointers—pointers to data. Borrowing a value means creating a reference
to it. That reference has its own lifetime. When a reference propagates across a function boundary
(as a return value or when stored in a struct), the compiler cannot infer, from within a single
function, how long the reference will live—the programmer must use `'a` to supply the information
that “this return value and this parameter share a lifetime.”

The Rust community did not stand still. Lifetime elision rules let most simple functions go
unannotated. NLL landed in the 2018 edition, releasing borrows from lexical scope. But when a
reference has to be stored in a struct, returned from a function, or captured by a closure—**the
model itself dictates that the programmer must annotate the relationships among references.**

---

## A Different Angle: Borrowing Is Not a Pointer, but a Token

YaoXiang's core design is documented in
[RFC-009 (Ownership Model)](../rfc/accepted/009-ownership-model.md). It did not change the default
semantics (everything is Move), but changed **the nature of borrowing**.

In YaoXiang, `&T` and `&mut T` **are not pointers**. They are **zero-sized compile-time
tokens**—type-level proofs of access permission. Borrowing a value does not create a pointer to it;
it creates a proof that “I am allowed to access it”:

```
&T     →  保证数据不可变。实现 Dup（可复制），多个只读令牌共存安全
&mut T →  保证独占可变。不实现 Dup（线性），同一来源只能有一个
```

In Rust, you write `&` at the call site (`distance(&p1, &p2)`). In YaoXiang, when the compiler sees
that a function signature requires `&Point`, it automatically creates a token at the call site—the
call site becomes `distance(p1, p2)`. The cost is that the function author's signature must declare
`&`; otherwise, the default Move consumes ownership:

```yaoxiang
# An & is required in the signature—the compiler sees &Point and automatically creates a token at the call site
check_dimensions: (v: &Vec3) -> Bool = { ... }
check_bounds: (v: &Vec3) -> Bool = { ... }

v = Vec3(1.0, 2.0, 3.0)
if check_dimensions(v) and check_bounds(v) {  # An &Vec3 token is created automatically each time
    # v is still available
}
```

In Rust, you put `&` at the call site; in YaoXiang, you put it at the definition site. The
annotation did not disappear—its position changed.

---

## The Branding Mechanism: `'a` Hidden Inside the Compiler

Users never encounter this—but you need to understand it to understand what YaoXiang actually does.

The compiler internally assigns every borrow token a unique compile-time ID:

```
用户看到的编译器内部表示
────────────────────────────────────────
&Point         →  ReadToken(Point, #N)
&mut Point     →  WriteToken(Point, #M)
```

When you access a field through `&Point` and obtain an `&Float`, the latter carries a derived brand:
`#N.field_x`. When you Move an `&mut` token to another variable, the compiler knows that the
original variable no longer holds it—this is a foundational capability of Move semantics.

**`#N` is `'a`.** The prefix relationship—`#N` is a prefix of `#N.field_x`—is the outlives
constraint. The same information. Rust programmers write `'a`; YaoXiang's compiler writes `#N`.

The only difference is the inference success rate. Rust's elision rules and NLL cover roughly 80% of
cases. YaoXiang's bet is: **If the language design gives the compiler cleaner input, can it cover
more?**

This bet is supported by several language constraints:

- **No variable shadowing**—`x` has only one identity within this scope, so the compiler need not
  distinguish “which x do you mean?”
- **Explicit `return`**—what escapes a block is written down, so the compiler need not infer “is the
  last line the return value?”
- **A new binding for each `for` iteration**—variables in different iterations do not interfere, so
  the compiler need not track “what changed in the previous iteration?”

These are not “specifications.” Unlike the meaningless ritual of Java getters and setters, each one
**turns information the compiler would otherwise have to infer into information already stated in
the program**. The compiler need not guess “Which variable do you mean?”, “Did this value escape?”,
or “How does the loop variable change across iterations?”—the answers are in the code.

---

## What Branding Can Do—and So Can Rust

Because tokens are ordinary types, they follow all the rules of ordinary types. There are no special
prohibitions such as “references cannot be returned,” “references cannot be stored in structs,” or
“closures cannot capture references.” **But Rust can do all of that too—Rust can do everything
described here.** The difference is not capability, but who writes the annotation.

**Returning references—the Rust programmer writes `'a`; the YaoXiang compiler writes `#N`:**

```yaoxiang
Point.get_x: (self: &Point) -> (&Float, &Point) = {
    return (&self.x, self)
}

p = Point(1.0, 2.0)
(px_ref, p) = p.get_x()   # The token propagates to the caller; the compiler tracks the brand derivation chain
```

Rust does the same thing, except the programmer must write `'a` to connect the input and output. In
YaoXiang, the compiler derives it automatically through the brand path—`px_ref` (`#N.field_x`) is
derived from `p` (`#N`). The same constraint, recorded in a different way.

**A struct holding a reference—no lifetime parameter:**

```yaoxiang
Window: Type = {
    target: Point,
    view: &Point,   # A token field, no different from any other field
}
```

In Rust, when a struct has a reference field, `'a` must appear in the struct definition and every
`impl` block—the programmer explicitly annotates the lifetime constraint `Window<'a>`. In YaoXiang,
`view: &Point` does not write `'a`, but the brand ID still plays exactly the same role inside the
compiler—when the `Window` instance is destroyed, the token inside dies with it. The same guarantee,
with different visibility.

**Closure capture—zero-cost copying of a Dup token:**

```yaoxiang
filter_by_threshold: (items: List(Point), threshold: &Float) -> List(Point) = {
    items.filter(|p| p.x > threshold)   # The threshold token is copied into the closure at zero cost
}
```

`&Float` implements Dup (copyable), and capturing it in a closure is like capturing a zero-sized
integer. It follows the same rules as automatic borrowing at function calls. Zero annotations for
the user.

---

## The Cost: Annotations Disappear from Signatures

Rust's `'a` has a commonly cited value: it is also documentation.
`fn split_at_mut<'a>(slice: &'a mut [T], mid: usize) -> (&'a mut [T], &'a mut [T])`—`'a` tells the
reader that the two returned slice references refer to the same original data.

In practice, that argument has limited force—most Rust beginners do not read `'a` as documentation;
they copy it as a compiler-required incantation. But in fairness: in complex borrowing scenarios,
Rust's `'a` at least gives you a starting point for tracing data flow. In YaoXiang, you have to
understand the brand derivation chain—the brands are invisible to users, so this depends on tooling,
and the tooling has not yet matured.

---

## Token Conflict Detection: One Proof Pipeline

Rust has a separate “borrow checker.” YaoXiang's **design direction** is to unify borrow conflicts
into the proof pipeline of type checking
([RFC-027 (Compile-Time Predicates and Unified Static Verification)](../rfc/accepted/027-compile-time-evaluation-types.md)).

A token conflict is a Hoare proposition:

```
{ 冲突的 ReadToken 已死 } data.push(4) { WriteToken 安全获取 }
```

```yaoxiang
# &mut T is a linear type—after the Move, the original variable no longer holds it
bad: (p: &mut Point) -> Void = {
    p2: &mut Point = p    # The WriteToken transfers from p to p2
    p.x = 10.0            # { p holds the WriteToken } p.x = 10.0 { safe }
}                          # → p's WriteToken has been moved → Disproved

# &T is Dup—copyable
good: (p: &Point) -> Void = {
    p2: &Point = p        # Copy the read-only token
    print(p.x)            # OK, two read-only tokens coexist
}
```

Token conflicts share the same error-reporting path as type errors and predicate-verification
failures. You do not have to learn two diagnostic systems. **But the cost is this:** A complex token
conflict in Rust produces a carefully worded borrow-checking error; in YaoXiang, it may appear as
"WriteToken(#7.field_x) conflicts with WriteToken(#7)"—technically accurate, but the brand IDs are
meaningless to a human reader. The interpretability of error messages remains an unverified area.

---

## The `ref` Keyword: Automatically Choosing Rc/Arc

Tokens cannot cross tasks (cross threads)—they are compile-time proofs, not runtime values. To share
across scopes, use `ref`:

```yaoxiang
shared_data = ref Point(1.0, 2.0)   # The compiler's escape analysis automatically selects Rc or Arc

spawn {
    print(shared_data.x)   # Cross-task → the compiler selects Arc
}
```

- Does not escape into a `spawn` block → `Rc` (non-atomic reference counting)
- Escapes into a `spawn` block → `Arc` (atomic reference counting)

The cost: when reading the code, you cannot know locally whether `ref` is Rc or Arc. A refactor
(such as wrapping the code in a `spawn` block) may silently change the reference-counting
implementation—you will not get a compiler warning. The performance change is implicit.

---

## The Current Hard Problem: RAII Is Too Coarse

As mentioned earlier, tokens are values, and their lifetimes are managed by RAII. But the RAII rule
for ordinary values is: **a value lives until the end of its scope.** This is exactly the problem
Rust had before NLL—the borrow lasted until the end of the entire block even after you no longer
used it.

```yaoxiang
process: (data: &mut Data) -> Void = {
    header_view: &Header = data.header()    # Derived from &mut Data
    header_info = parse_header(header_view) # ← last use of header_view
    # header_view does not need to live until the function ends—
    # but RAII keeps it alive until }

    data.modify(header_info)   # ❌ The ReadToken is still "alive"; the WriteToken is blocked
}
```

Rust's NLL analysis uses the last use rather than the lexical scope. YaoXiang needs the same
capability. The approach currently being developed is to integrate token-liveness analysis into the
proof pipeline as well—in three tiers:

1. **Fast path**—reuse the existing BorrowChecker (a linear scan at the IR instruction level). Cases
   where a token is exhausted within the same basic block pass directly
2. **Structural analysis**—brand-tree prefix matching (to determine who conflicts with whom) + DAG
   consumer queries (to determine whether a token's last consumer is after the current node)
3. **SMT solving**—activated only when logical reasoning is needed, such as for loop conditions

The proof-pipeline infrastructure (`Proved/Disproved/Unproven` three-valued return, Z3 SMT backend,
assumption stack) has already been partially implemented in `src/frontend/core/typecheck/proof/`.
The ownership layer (`layers/ownership.rs`) is still a skeleton—it returns `Proved` directly and
performs no actual checks. It is being filled in.

The current solution is to manually nest blocks to shorten the token's scope:

```yaoxiang
process: (data: &mut Data) -> Void = {
    header_info = {
        header_view: &Header = data.header()
        parse_header(header_view)
    }   # header_view is released when the block ends
    data.modify(header_info)   # ✅
}
```

This is real friction. Everyone coming from Rust will encounter it. Whether it can be eliminated
depends on how effectively the pipeline is integrated into the ownership layer.

---

## The Hardest Question: the Fallback

Rust's `'a` is not only a burden—it is also a fallback. When the compiler cannot infer, the
programmer annotates the lifetime relationships and the compiler verifies them. **You have a pen.**

YaoXiang's fallback should theoretically be a compile-time **proof function** (RFC-027 §4.2): the
compiler's automatic derivation fails → the programmer writes a function whose return type is the
proposition “tokens do not conflict” → the compiler verifies the function's type. But—

What would a “tokens do not conflict” proof function look like? How does a user construct a value of
type `WriteTokenAvailable`? Do they need to understand the prefix relationship between the brand IDs
`#N` and `#N.field_x`?

**If a proof function requires users to understand brand IDs, we have merely replaced `'a` with
another spelling—`#1`. We have saved nothing.**

There is no answer yet. This is the point at which the entire experiment is most likely to become
stuck.

---

## Nine Iterations of RFC-009

This design was not conceived in an ivory tower. RFC-009 went through nine major versions:

| Version | Key change                                                                                                                      | Why it was overturned                                                                |
| ------- | ------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| v1–v7   | Based on the Rust ownership model, progressively adding consumption analysis, inverse functions, and field-level mutability     | Overengineered; complexity got out of control                                        |
| **v8**  | “Bare-bones borrowing”—`&T`/`&mut T` could only be used as parameters, not returned, stored in structs, or captured by closures | Three hard-coded prohibitions. Expressiveness was severely constrained               |
| **v9**  | Borrow-token system—`&T`/`&mut T` are ordinary types and obey ordinary rules                                                    | Eliminated special rules, but pushed brand tracking down into the compiler internals |

The leap from v8 to v9 is the real breakthrough: from three prohibitions to zero special rules. But
what v9 eliminates are user-visible rules, not the system's intrinsic complexity—the branding
mechanism, derivation tracking, and same-origin conflict detection still exist; they have merely
moved inside the compiler. Unifying borrow checking into the proof pipeline is one direction, but
whether it works on real code, and how the fallback should be designed, are still being validated.

---

## Final Thoughts

We have not eliminated `'a`. `#1` is `'a`—the same information in a different place.

The experiment's wager is that language-design constraints (no shadowing, explicit `return`, a new
`for` binding, `{}` DAG semantics) give the compiler cleaner input, and brand derivation may succeed
automatically in most cases where Rust's lifetime-elision rules fail. If it does—users no longer
need to write `'a`, distinguish between annotations and elision, or learn the borrow checker. If it
does not—or if the fallback mechanism (proof function) requires users to understand brand IDs—then
it is merely a reinvention.

Work in progress. I will write again once we have results.

---

_YaoXiang is a programming language under development. See the ownership model in
[RFC-009](../rfc/accepted/009-ownership-model.md), closure capture in
[RFC-023](../rfc/deprecated/023-closure-capture-model.md), and the concurrency model in
[RFC-024](../rfc/accepted/024-concurrency-model.md)._

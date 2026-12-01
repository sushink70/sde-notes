# The Rust Mastery Guide: Mental Models for Thinking Properly and Efficiently

> Audience: someone who wants to *reason* about Rust, not just write it, and who also wants to review AI-generated Rust code critically.
> Format: plain Markdown with ASCII diagrams only.

---

## Table of Contents

0. How to use this guide, and the one big idea
1. Core language
   1.1 Ownership, borrowing, slices, lifetimes
   1.2 Structs, enums, `match`, `Option`, `Result`, `?`
   1.3 Traits, generics, static vs dynamic dispatch
   1.4 Collections, iterators, closures
   1.5 Cargo, crates, modules, features
2. Memory and type design
   2.1 Stack vs heap, cost of `clone` and allocation
   2.2 `Box`, `Rc`, `Arc`, `RefCell`, `Mutex`: when each is justified
   2.3 Making invalid states unrepresentable
3. Concurrency and async
   3.1 `Send`, `Sync`, threads, channels, locks, atomics
   3.2 `async`/`await` and Tokio
   3.3 Deadlocks, blocking in async, cancellation, locks across `.await`
4. Architecture
   4.1 Module and crate boundaries, trait interfaces, API design
   4.2 Error strategy (`thiserror` vs `anyhow`)
   4.3 Transactions, retries, timeouts, backpressure, logging/tracing, security
   4.4 A real reference architecture (ASCII)
5. DSA and performance
   5.1 Complexity and data-structure choice
   5.2 Profiling and benchmarking
6. Verification
   6.1 Unit, integration, property tests, fuzzing
   6.2 `clippy`, `rustfmt`, `cargo audit`, Miri
   6.3 Vetting crates an AI suggests
7. `unsafe` and FFI
8. Review checklists and a study plan

---

## 0. How to use this guide, and the one big idea

### 0.1 The one big idea

Rust is a language where **the compiler tracks three things that other languages leave to discipline**:

1. **Who owns each value** (and therefore who must clean it up).
2. **Who may access it right now, and how** (shared read, or exclusive write, never both).
3. **How long each reference stays valid** relative to the thing it points to.

Almost every Rust error message, every design pattern, and every "why won't this compile" moment is one of those three questions in disguise. When you feel lost, ask:

```
 +---------------------------------------------------------+
 |  Q1. Who OWNS this value?          (ownership)          |
 |  Q2. Who can ACCESS it, and HOW?   (borrowing: & / &mut)|
 |  Q3. How LONG does the access last?(lifetimes)          |
 +---------------------------------------------------------+
```

### 0.2 The mental model of a Rust program at runtime

```
 Process memory (simplified)
 +--------------------------------------------------------------+
 |  Code (text)      : your compiled functions                  |
 +--------------------------------------------------------------+
 |  Static data      : string literals ("hi"), `static` items   |
 +--------------------------------------------------------------+
 |  Heap             : Box, Vec buffers, String buffers, Arc... |
 |      ^  grows via the allocator (malloc-like), manual lifetime|
 |      |  managed by OWNERS (Drop), not a garbage collector     |
 +--------------------------------------------------------------+
 |  (unused address space)                                      |
 +--------------------------------------------------------------+
 |  Stack (per thread): local variables, fn args, return addrs  |
 |      grows/shrinks with function calls, very cheap           |
 +--------------------------------------------------------------+
```

There is **no garbage collector**. Memory is freed when the owner goes out of scope (`Drop`). This is called **RAII** (Resource Acquisition Is Initialization). The same mechanism closes files, unlocks mutexes, and returns database connections to a pool.

### 0.3 How compilation flows

```
 source (.rs)
    |
    v
 Lexer/Parser  ->  AST
    |
    v
 Name resolution, macro expansion
    |
    v
 Type checking + trait resolution   (generics are checked here)
    |
    v
 MIR  (Mid-level IR)  <--- borrow checker runs HERE (NLL)
    |
    v
 Monomorphization (generics -> concrete copies)
    |
    v
 LLVM IR -> optimization -> machine code
```

Two consequences you should internalize:

- The borrow checker is a **static analysis on MIR**. It has no runtime cost. All the safety is paid for at compile time.
- **Monomorphization** means `Vec<i32>` and `Vec<String>` are different compiled code. Generics are fast but can bloat binary size and compile time.

---

# 1. Core Language

## 1.1 Ownership, borrowing, slices, lifetimes

### 1.1.1 Ownership: the three rules

1. Every value has exactly one **owner** (a variable, a field, an element in a collection, etc.).
2. There is only one owner at a time.
3. When the owner goes out of scope, the value is **dropped** (its destructor runs, memory is freed).

```rust
fn main() {
    let s = String::from("hello"); // s owns a heap buffer
    // use s
} // s goes out of scope here -> Drop runs -> heap buffer freed
```

### 1.1.2 Move semantics

Assigning or passing a non-`Copy` value **moves** ownership. The old binding becomes unusable.

```rust
let a = String::from("hi");
let b = a;          // ownership moves a -> b
// println!("{a}"); // ERROR: borrow of moved value `a`
```

What actually happens in memory:

```
 BEFORE move                       AFTER `let b = a;`
 stack            heap             stack             heap
 +-------+       +-----+          +-------+        +-----+
 | a:    |       |     |          | a: (dead)      |     |
 | ptr --+-----> |"hi" |          +-------+        |"hi" |
 | len=2 |       +-----+          | b:    |  ----> +-----+
 | cap=2 |                        | ptr --+--+
 +-------+                        | len=2 |
                                  | cap=2 |
                                  +-------+
 Only the 3 words (ptr,len,cap) are copied (a shallow "memcpy").
 The heap buffer is NOT duplicated. `a` is marked unusable so
 there is never a double free.
```

**Why this matters:** a move is *cheap* (copy a few words). A `clone` is *expensive* (allocate and copy the heap data). Rust forces you to write `.clone()` explicitly so costs are visible in the source.

### 1.1.3 `Copy` vs `Clone`

| Trait | Meaning | Cost | Example types |
|-------|---------|------|---------------|
| `Copy` | Implicit bitwise duplication on assignment | Trivial | `i32`, `f64`, `bool`, `char`, `&T`, tuples of `Copy` |
| `Clone` | Explicit `.clone()`, may allocate | Varies | `String`, `Vec<T>`, `Arc<T>` (cheap), `HashMap` |

A type can be `Copy` only if all its fields are `Copy` and it has no `Drop` impl. `String` can never be `Copy` because duplicating it implicitly would hide a heap allocation and create double-free risk.

### 1.1.4 Borrowing: references

A reference lets you use a value without taking ownership.

- `&T`: **shared** reference. Many may exist at once. Read-only (barring interior mutability).
- `&mut T`: **exclusive** reference. Exactly one may exist, and no `&T` may coexist.

This is the **aliasing XOR mutability** rule:

```
   +----------------------------------------------+
   |  At any point, for a given value, you may    |
   |  have EITHER:                                |
   |     * any number of  &T   (aliased, read)    |
   |     * exactly one    &mut T (unique, write)  |
   |  but NEVER both at the same time.            |
   +----------------------------------------------+
```

Why? Consider this classic bug that Rust prevents:

```rust
let mut v = vec![1, 2, 3];
let first = &v[0];     // shared borrow into v's buffer
v.push(4);             // needs &mut v; may REALLOCATE the buffer
println!("{first}");   // first would now dangle -> use-after-free in C++
```

Rust rejects this at compile time. In C++ the same code is undefined behavior (iterator/pointer invalidation).

```
 v (Vec) before push           after push (reallocated)
 +-----+                       +-----+
 |ptr--+--> [1][2][3]  (old)   |ptr--+--> [1][2][3][4][ ][ ]...  (new)
 +-----+        ^              +-----+
 first ---------+  (old buffer was freed: DANGLING)
```

### 1.1.5 Non-Lexical Lifetimes (NLL)

A borrow lasts from where it is created to its **last use**, not to the end of the block. This makes many programs compile that older Rust rejected.

```rust
let mut s = String::from("x");
let r = &s;
println!("{r}");   // last use of r
s.push('y');       // OK: r's borrow already ended
```

### 1.1.6 Slices

A slice is a **borrowed view** into contiguous data. It is a *fat pointer*: (pointer, length).

```rust
let a = [10, 20, 30, 40, 50];
let s: &[i32] = &a[1..4];   // [20, 30, 40]
let text = String::from("héllo");
let t: &str = &text[0..1];  // "h"  (str slices are BYTE ranges, must be on char boundaries)
```

```
 array a:   [10][20][30][40][50]
 slice s:        ^--- ptr      len = 3
                 +---------+
 s = (ptr to 20, len 3)   two words on the stack, no heap allocation
```

Key points:
- `&[T]` and `&str` are **fat pointers** (16 bytes on 64-bit).
- `&str` is guaranteed valid UTF-8; slicing at a non-boundary panics.
- **Idiom:** accept `&str` not `&String`, `&[T]` not `&Vec<T>`. It is strictly more general because of **deref coercion** (`&String` auto-converts to `&str`).

```rust
fn count_words(s: &str) -> usize { s.split_whitespace().count() }
// accepts: &String, &str, &Box<str>, etc.
```

### 1.1.7 Lifetimes

A **lifetime** is the compiler's name for "the region of code during which a reference is valid". Lifetime annotations (`'a`) do **not** change how long anything lives. They only **describe relationships** between the lifetimes of references so the compiler can verify no reference outlives its data.

```rust
fn longest<'a>(x: &'a str, y: &'a str) -> &'a str {
    if x.len() >= y.len() { x } else { y }
}
```

Read it as: "the returned reference is valid for no longer than the *shorter* of x and y".

```
 let a = String::from("long string");      ---+ 'a_owner
 let result;                                   |
 {                                             |
     let b = String::from("xyz");          -+  | 'b_owner (shorter)
     result = longest(&a, &b);              |  |
 }   // b dropped here  <---------------------+  |
 // println!("{result}");  // ERROR: result might point to b, which is gone
```

#### Lifetime elision rules (why you rarely write them)

The compiler applies three rules to function signatures:

1. Each reference parameter gets its own distinct lifetime.
2. If there is exactly one input lifetime, it is assigned to all output lifetimes.
3. If one of the inputs is `&self` or `&mut self`, its lifetime is assigned to all outputs.

```rust
fn first_word(s: &str) -> &str { ... }
// elided form of: fn first_word<'a>(s: &'a str) -> &'a str
```

#### Lifetimes in structs

A struct holding a reference must declare the lifetime:

```rust
struct Parser<'src> {
    input: &'src str,
    pos: usize,
}
impl<'src> Parser<'src> {
    fn next_token(&mut self) -> Option<&'src str> { /* ... */ None }
}
```

Returning `&'src str` (not tied to `&mut self`) is deliberate: the token borrows from the *input*, not from the parser, so you can keep tokens while continuing to parse.

#### `'static`

`'static` means "can live for the entire program", **not** "is immortal". Two common meanings:
- A reference to data baked into the binary (`"literal"`).
- A *bound* `T: 'static` meaning "T contains no non-static borrows" (it owns its data). Required by `thread::spawn` and `tokio::spawn` because the new task may outlive the current stack frame.

> Common misconception: "`T: 'static` means T lives forever." No. `String` is `'static` as a bound, yet it is dropped normally.

#### Higher-ranked and variance (awareness level)

- `for<'a> Fn(&'a str) -> &'a str`: a closure that works for *any* lifetime (higher-ranked trait bound, "HRTB").
- Variance: `&'long T` can be used where `&'short T` is expected (covariant). `&mut T` is invariant in `T`. You rarely need to think about this, but it explains some confusing errors with `&mut &'a T`.

### 1.1.8 Common ownership patterns and fixes

| Symptom | Usual cause | Fix |
|---------|-------------|-----|
| "borrow of moved value" | Value moved into a call | Pass `&x`, or `.clone()` if you truly need two owners, or restructure |
| "cannot borrow as mutable because also borrowed as immutable" | Overlapping `&` and `&mut` | Shorten the shared borrow's scope; split the struct; use indices instead of references |
| "returns a reference to local variable" | Returning `&` to something dropped at end of fn | Return an owned value |
| "lifetime may not live long enough" | Signature promises more than the body proves | Adjust annotations or return owned data |
| Fighting the borrow checker inside a loop | Holding a borrow across mutation | Collect needed data first (indices/keys), then mutate |

**Design heuristic:** if lifetimes get complicated, it usually means you are storing references in long-lived structures. Prefer **owning** data (`String`, `Vec`, `Arc`) in long-lived types and use references for short-lived function arguments.

---

## 1.2 Structs, enums, `match`, `Option`, `Result`, `?`

### 1.2.1 Structs

Three flavors:

```rust
struct Point { x: f64, y: f64 }      // named fields
struct Meters(f64);                  // tuple struct ("newtype" when 1 field)
struct Marker;                       // unit struct (zero-sized)
```

Methods live in `impl` blocks:

```rust
impl Point {
    fn new(x: f64, y: f64) -> Self { Self { x, y } }   // associated fn (no self)
    fn norm(&self) -> f64 { (self.x * self.x + self.y * self.y).sqrt() } // borrows
    fn scale(&mut self, k: f64) { self.x *= k; self.y *= k; }           // mutably borrows
    fn into_tuple(self) -> (f64, f64) { (self.x, self.y) }              // consumes
}
```

Receiver choice communicates intent:

| Receiver | Meaning | Caller afterwards |
|----------|---------|-------------------|
| `&self` | read | still usable |
| `&mut self` | modify | still usable |
| `self` | consume / transform | value is gone |

#### Memory layout

By default Rust may **reorder fields** to minimize padding (`repr(Rust)`). Use `#[repr(C)]` for C-compatible layout (needed for FFI), `#[repr(transparent)]` for newtypes that must have the same ABI as the inner type.

```
 struct S { a: u8, b: u32, c: u8 }
 repr(C):   [a][pad pad pad][b b b b][c][pad pad pad]  = 12 bytes
 repr(Rust) may reorder to: [b b b b][a][c][pad pad]   =  8 bytes
```

### 1.2.2 Enums (algebraic data types)

Rust enums are **sum types**: a value is exactly one variant, and each variant can carry data.

```rust
enum Shape {
    Circle { radius: f64 },
    Rect { w: f64, h: f64 },
    Triangle(f64, f64, f64),
    Empty,
}
```

Memory: a tagged union. Size = largest variant + tag (the compiler also uses **niche optimization**: `Option<&T>` and `Option<Box<T>>` are the same size as the pointer, because null represents `None`).

```
 Shape:  [ tag | payload sized for the largest variant ]
 Option<Box<T>>:  [ ptr ]     null = None, non-null = Some   (no extra tag!)
```

### 1.2.3 `match` and pattern matching

`match` is **exhaustive**: the compiler refuses to compile if a variant is unhandled. This is a major source of Rust's reliability: add a variant and the compiler lists every place to update.

```rust
fn area(s: &Shape) -> f64 {
    match s {
        Shape::Circle { radius } => std::f64::consts::PI * radius * radius,
        Shape::Rect { w, h } => w * h,
        Shape::Triangle(a, b, c) => {
            let p = (a + b + c) / 2.0;
            (p * (p - a) * (p - b) * (p - c)).sqrt()
        }
        Shape::Empty => 0.0,
    }
}
```

Pattern features:

```rust
match n {
    0 => "zero",
    1 | 2 => "small",                 // alternation
    3..=9 => "digit",                 // range
    x if x % 2 == 0 => "even",        // guard
    _ => "other",                     // wildcard
}

let msg = match opt { Some(n @ 1..=5) => n, Some(n) => n * 2, None => 0 }; // binding with @

if let Some(x) = opt { /* one-arm match */ }
let Some(x) = opt else { return; };    // let-else: early exit
while let Some(top) = stack.pop() { }
```

**Design habit:** avoid `_ =>` catch-alls on enums you own. A wildcard silently swallows future variants and defeats exhaustiveness checking.

### 1.2.3b Match ergonomics and binding modes

Matching on a reference auto-borrows bindings:

```rust
let s: &Shape = &shape;
match s { Shape::Circle { radius } => /* radius: &f64 */ {} , _ => {} }
```

Use `ref`/`ref mut` only in rare older-style code; modern "default binding modes" handle it.

### 1.2.4 `Option<T>`: no null

```rust
enum Option<T> { None, Some(T) }
```

Rust has no null references. "Maybe absent" is encoded in the type, and you must handle it.

Essential combinators:

| Method | Purpose |
|--------|---------|
| `map(f)` | transform the inside if `Some` |
| `and_then(f)` | chain fallible steps (flatMap) |
| `unwrap_or(v)` / `unwrap_or_else(f)` / `unwrap_or_default()` | provide fallback |
| `ok_or(e)` / `ok_or_else(f)` | convert to `Result` |
| `filter(p)`, `take()`, `replace(v)`, `as_ref()`, `as_mut()`, `as_deref()` | ownership-aware helpers |
| `?` | early return `None` |

```rust
fn first_even(v: &[i32]) -> Option<i32> {
    v.iter().copied().find(|x| x % 2 == 0)
}
```

`unwrap()` / `expect("msg")` panic on `None`. Acceptable in tests, prototypes, and where an invariant *proves* it cannot fail (document with `expect("reason")`). Not acceptable for input-dependent failures.

### 1.2.5 `Result<T, E>`: recoverable errors

```rust
enum Result<T, E> { Ok(T), Err(E) }
```

```rust
use std::fs;
use std::num::ParseIntError;

fn read_number(path: &str) -> Result<i32, Box<dyn std::error::Error>> {
    let text = fs::read_to_string(path)?;     // io::Error -> Box<dyn Error>
    let n: i32 = text.trim().parse()?;        // ParseIntError -> Box<dyn Error>
    Ok(n)
}
```

### 1.2.6 The `?` operator, precisely

`expr?` desugars roughly to:

```rust
match expr {
    Ok(v) => v,
    Err(e) => return Err(From::from(e)),   // note the From conversion!
}
```

Three facts to remember:
1. It **returns early** from the enclosing function.
2. It calls `From::from` on the error, so error types auto-convert when a `From` impl exists. This is how `thiserror`'s `#[from]` works.
3. It works on `Option` (in functions returning `Option`) and `Result`, but you cannot mix them without explicit conversion (`ok_or`, `.ok()`).

```
 Function call chain with ?:

 main -> load_config? -> read_file? -> io::read
                                          |
          Err(io::Error) <----------------+  each `?` converts and propagates up
```

### 1.2.7 Panics vs errors

| | `Result` | `panic!` |
|---|----------|----------|
| Meaning | Expected failure the caller may handle | Bug / violated invariant / unrecoverable |
| Examples | file missing, bad input, network down | index out of bounds, `unwrap` on `None`, arithmetic overflow (debug) |
| Library rule | Return `Result` | Panic only for contract violations; document under `# Panics` |

Panics unwind the stack (running `Drop`) by default; with `panic = "abort"` they terminate immediately. A panic inside a thread poisons any `Mutex` it held (see §3).

---

## 1.3 Traits, generics, static vs dynamic dispatch

### 1.3.1 Traits

A trait is a set of method signatures (and optionally default bodies) that types can implement. It is Rust's mechanism for **shared behavior** and **polymorphism**.

```rust
trait Summary {
    fn author(&self) -> String;
    fn summarize(&self) -> String {                 // default method
        format!("(Read more from {}...)", self.author())
    }
}

struct Tweet { user: String, text: String }
impl Summary for Tweet {
    fn author(&self) -> String { format!("@{}", self.user) }
}
```

Key traits you must know cold:

| Trait | Role |
|-------|------|
| `Clone`, `Copy` | duplication |
| `Debug`, `Display` | formatting (`{:?}`, `{}`) |
| `PartialEq`, `Eq`, `PartialOrd`, `Ord`, `Hash` | comparison and hashing |
| `Default` | zero/empty value |
| `From`/`Into`, `TryFrom`/`TryInto` | conversions |
| `AsRef`, `AsMut`, `Borrow` | cheap reference conversions |
| `Deref`, `DerefMut` | smart-pointer behavior |
| `Drop` | destructor |
| `Iterator`, `IntoIterator`, `FromIterator`, `Extend` | iteration |
| `Fn`, `FnMut`, `FnOnce` | callables / closures |
| `Send`, `Sync` | thread-safety markers (auto traits) |
| `Error` | standard error interface |

`#[derive(...)]` auto-generates implementations for many of them.

#### Orphan rule (coherence)

You may implement a trait for a type only if **either the trait or the type is local to your crate**. This prevents two crates from giving conflicting implementations. The workaround for foreign-on-foreign is the **newtype pattern** (wrap the type in your own struct).

### 1.3.2 Generics

```rust
fn largest<T: PartialOrd + Copy>(xs: &[T]) -> T {
    let mut m = xs[0];
    for &x in xs { if x > m { m = x; } }
    m
}

// where clause: clearer for many bounds
fn process<T, U>(t: T, u: U) -> String
where
    T: std::fmt::Display + Clone,
    U: Into<String>,
{ format!("{t} {}", u.into()) }
```

Generic structs and impls:

```rust
struct Stack<T> { items: Vec<T> }
impl<T> Stack<T> {
    fn push(&mut self, t: T) { self.items.push(t) }
}
impl<T: std::fmt::Debug> Stack<T> {         // conditional methods
    fn dump(&self) { println!("{:?}", self.items) }
}
```

Const generics: `struct Matrix<const R: usize, const C: usize>([[f64; C]; R]);`

#### Associated types vs generic parameters

```rust
trait Iterator { type Item; fn next(&mut self) -> Option<Self::Item>; }
```

Use an **associated type** when there is exactly one natural choice per implementing type (an iterator has one `Item`). Use a **generic parameter** when a type can implement the trait multiple ways (`From<A>` and `From<B>` for the same type).

#### `impl Trait`

```rust
fn evens(v: &[i32]) -> impl Iterator<Item = &i32> + '_ { v.iter().filter(|x| **x % 2 == 0) }
fn show(x: impl std::fmt::Display) { println!("{x}") }   // sugar for a generic param
```
In return position it means "some single concrete type that implements this", hidden from the caller. It cannot return two different concrete types from different branches (use `Box<dyn Trait>` or an enum for that).

### 1.3.3 Static vs dynamic dispatch

This is a fundamental performance and design trade-off.

**Static dispatch (generics / `impl Trait`)**: the compiler generates a specialized copy of the function per concrete type (monomorphization) and calls are resolved at compile time.

**Dynamic dispatch (`dyn Trait`)**: one copy of the code; the concrete method is looked up at runtime through a **vtable**.

```
 &dyn Shape  is a FAT POINTER (2 words):
 +-----------+        +-----------------------+
 | data ptr -+------> | concrete Circle {..}  |
 +-----------+        +-----------------------+
 | vtable ptr+---+
 +-----------+   |    vtable for (Circle as Shape):
                 +--> +----------------------+
                      | drop_in_place fn     |
                      | size, align          |
                      | area()  -> fn ptr    |
                      | perimeter() -> fn ptr|
                      +----------------------+
 call s.area()  =>  load fn ptr from vtable, indirect call
```

| | Static (`T: Trait`) | Dynamic (`dyn Trait`) |
|---|---|---|
| Resolution | compile time | runtime (vtable) |
| Inlining | yes, full optimization | generally no |
| Binary size | grows (one copy per type) | small |
| Heterogeneous collections | no (`Vec<T>` is one type) | yes (`Vec<Box<dyn Trait>>`) |
| Compile time | slower | faster |
| Extra indirection | none | pointer + vtable call |

```rust
// static
fn total_area<S: Shape>(shapes: &[S]) -> f64 { shapes.iter().map(|s| s.area()).sum() }

// dynamic: mixed kinds in one Vec
fn total_area_dyn(shapes: &[Box<dyn Shape>]) -> f64 { shapes.iter().map(|s| s.area()).sum() }
```

#### Object safety (dyn compatibility)

A trait can be used as `dyn Trait` only if it is **dyn-compatible**: methods can't return `Self`, can't have generic type parameters (unless `where Self: Sized`), and no associated consts etc. Reason: the vtable needs a fixed set of fixed-signature function pointers.

**Rule of thumb:**
- Hot paths, performance-sensitive code, small closed sets of types: **generics**.
- Plugin systems, heterogeneous collections, reducing compile times, stable API boundaries: **`dyn Trait`**.
- Closed set known at compile time and you want exhaustiveness: **an `enum`** (often faster than `dyn` and checkable by `match`).

### 1.3.4 Trait bounds on closures

```
 FnOnce  : can be called once (may move captured values out)   <- widest
   ^
 FnMut   : can be called many times, may mutate captures
   ^
 Fn      : can be called many times, only reads captures        <- narrowest
```

Every `Fn` is also `FnMut` and `FnOnce`. Accept the **most permissive bound you can** (`FnOnce` if you call once) to allow the most callers.

---

## 1.4 Collections, iterators, closures

### 1.4.1 The standard collections and when to use them

```
 Sequence:  Vec<T>   VecDeque<T>   LinkedList<T>   [T; N]   Box<[T]>
 Map/Set :  HashMap  HashSet  BTreeMap  BTreeSet
 Priority:  BinaryHeap
 Text    :  String   &str   OsString   PathBuf   CString
```

| Need | Use | Notes |
|------|-----|-------|
| Default growable list | `Vec<T>` | contiguous, cache-friendly, amortized O(1) push |
| Queue / deque | `VecDeque<T>` | ring buffer, O(1) both ends |
| Fast lookup by key | `HashMap<K,V>` | average O(1), unordered, SipHash by default (DoS-resistant, slower) |
| Sorted keys / range queries | `BTreeMap<K,V>` | O(log n), ordered iteration, `range()` |
| Dedup / membership | `HashSet<T>` / `BTreeSet<T>` | |
| Always get the max/min | `BinaryHeap<T>` | max-heap; wrap in `Reverse` for min |
| Fixed-size on stack | `[T; N]` | length is part of the type |
| `LinkedList` | almost never | poor cache behavior; `Vec`/`VecDeque` nearly always win |

#### `Vec<T>` internals

```
 Vec<T> on the stack: (ptr, len, cap)       heap buffer
 +-----+                                    [e0][e1][e2][  ][  ][  ]
 | ptr-+---------------------------------->  <-- len=3 -->
 | len=3|                                    <------- cap=6 ------->
 | cap=6|
 +-----+
 push when len==cap: allocate bigger buffer (usually 2x), move elements, free old.
```

Performance habits:
- `Vec::with_capacity(n)` when you know the size, to avoid repeated reallocations.
- `reserve`, `shrink_to_fit`, `extend`, `drain`, `retain`, `swap_remove` (O(1) unordered remove), `sort_unstable` (faster, not stable).
- Insert/remove in the middle is O(n).

#### `HashMap` essentials

```rust
use std::collections::HashMap;
let mut counts: HashMap<String, usize> = HashMap::new();
for w in text.split_whitespace() {
    *counts.entry(w.to_string()).or_insert(0) += 1;     // entry API: one lookup
}
```
- Keys need `Eq + Hash`. `f64` is not `Eq`/`Hash` (NaN) so wrap it or use ordered keys.
- Iteration order is **unspecified and randomized** per map. Never rely on it.
- Swap the hasher (`FxHash`, `ahash`) for speed when keys are trusted; keep SipHash when keys come from untrusted input (hash-flooding attacks).

#### Strings

```
 String  = owned, growable, UTF-8  (Vec<u8> with a UTF-8 guarantee)
 &str    = borrowed view of UTF-8 bytes (fat pointer)
 char    = a Unicode scalar value (4 bytes)
```
- `s.len()` is **bytes**, not characters.
- Indexing `s[i]` is disallowed. Use `chars()`, `char_indices()`, `bytes()`, or slice with byte ranges on boundaries.
- Grapheme clusters (what a human perceives as a character) need the `unicode-segmentation` crate.
- Build strings with `String::with_capacity`, `push_str`, `format!`, or `write!` into a `String`.

### 1.4.2 Iterators

An iterator implements `Iterator { type Item; fn next(&mut self) -> Option<Self::Item>; }`.

Three ways to iterate a collection `c`:

| Form | Yields | Collection afterwards |
|------|--------|-----------------------|
| `c.iter()` / `for x in &c` | `&T` | intact |
| `c.iter_mut()` / `for x in &mut c` | `&mut T` | intact (modified) |
| `c.into_iter()` / `for x in c` | `T` | **consumed** |

#### Lazy adapters vs consuming adapters

```
 source ──> map ──> filter ──> take ──> collect
 (lazy)    (lazy)   (lazy)    (lazy)   (CONSUMER: drives the pipeline)
 Nothing runs until a consumer pulls items. Items flow ONE AT A TIME
 through the whole chain (no intermediate Vec allocated).
```

```rust
let total: u32 = (1..=1_000)
    .filter(|n| n % 3 == 0)
    .map(|n| n * n)
    .take_while(|&n| n < 100_000)
    .sum();
```

Must-know methods:
- Adapters: `map`, `filter`, `filter_map`, `flat_map`, `flatten`, `enumerate`, `zip`, `chain`, `skip`, `take`, `skip_while`, `take_while`, `step_by`, `rev`, `peekable`, `windows`/`chunks` (on slices), `inspect`, `cloned`/`copied`, `scan`.
- Consumers: `collect`, `sum`, `product`, `count`, `fold`, `reduce`, `any`, `all`, `find`, `position`, `min`/`max`, `min_by_key`, `for_each`, `last`, `partition`, `unzip`.

`collect` is generic over the target: `Vec<_>`, `HashMap<_,_>`, `String`, `Result<Vec<_>, E>` (short-circuits on the first `Err`), `Option<Vec<_>>`.

```rust
let parsed: Result<Vec<i32>, _> = ["1", "2", "x"].iter().map(|s| s.parse::<i32>()).collect();
// Err(ParseIntError) because "x" failed
```

**Zero-cost abstraction:** the compiler typically optimizes iterator chains into the same machine code as a hand-written loop (often better, with bounds-check elimination and SIMD). Prefer iterators for clarity; use loops when control flow gets complicated.

Implementing your own:

```rust
struct Countdown(u32);
impl Iterator for Countdown {
    type Item = u32;
    fn next(&mut self) -> Option<u32> {
        if self.0 == 0 { None } else { self.0 -= 1; Some(self.0 + 1) }
    }
}
```

### 1.4.3 Closures

An anonymous function that can **capture** variables from its environment.

```rust
let factor = 3;
let times = |x: i32| x * factor;           // captures `factor` by reference
let mut log = Vec::new();
let mut record = |s: &str| log.push(s.to_string());   // captures log by &mut
let consume = move || println!("{factor}");           // `move` forces ownership capture
```

The compiler picks the **least restrictive capture mode** needed (by `&`, by `&mut`, or by move), and the closure's trait (`Fn`/`FnMut`/`FnOnce`) follows from *what the body does* with captures.

Internally, a closure is an **anonymous struct holding the captures** plus a call method:

```
 let k = 3; let f = |x| x * k;
 ==> struct Closure<'a> { k: &'a i32 }  impl Fn(i32)->i32 for Closure
 Each closure has a UNIQUE type. So you store them as generics (F: Fn(..)),
 as &dyn Fn(..), or as Box<dyn Fn(..)> (heap + vtable).
```

`move` is mandatory when a closure must outlive its creating scope (threads, `tokio::spawn`, returning a closure).

---

## 1.5 Cargo, crates, modules, features

### 1.5.1 Vocabulary

```
 Package   : what Cargo.toml describes (one or more crates)
 Crate     : a compilation unit; a binary (main.rs) or library (lib.rs)
 Module    : a namespace inside a crate (mod)
 Workspace : several packages sharing one Cargo.lock and target dir
```

### 1.5.2 Project layout

```
 my_app/
 ├── Cargo.toml          # manifest: deps, features, profiles
 ├── Cargo.lock          # exact resolved versions (commit it for binaries)
 ├── src/
 │   ├── main.rs         # binary crate root
 │   ├── lib.rs          # library crate root (optional, recommended)
 │   ├── bin/            # extra binaries
 │   └── domain/
 │       ├── mod.rs      # or domain.rs next to a domain/ dir
 │       └── user.rs
 ├── tests/              # integration tests (each file = separate crate)
 ├── benches/            # benchmarks
 ├── examples/
 └── build.rs            # optional build script
```

### 1.5.3 Modules and visibility

```rust
mod network {
    pub struct Client { pub timeout: u64, token: String }   // token is private
    impl Client { pub fn new() -> Self { Self { timeout: 30, token: String::new() } } }
    pub(crate) fn helper() {}        // visible within this crate only
    pub(super) fn parent_only() {}   // visible to the parent module
    mod internal { }                 // private
}
use network::Client;
use std::collections::{HashMap, HashSet};
use std::io::{self, Write};
```

Rules:
- Items are **private by default** (visible within the module and its children).
- `pub` exposes outward. `pub(crate)` is the workhorse for "internal but shared".
- Privacy is at the **module** level, not the type level. A parent module can't see a child's private items; a child can see its ancestors'.
- `pub use` **re-exports**, letting you curate a clean public API independent of file layout.

```
 crate (root)
 ├── mod config
 ├── mod domain
 │    ├── mod user      (pub struct User)
 │    └── mod order
 └── mod infra
      └── mod db
 Path examples: crate::domain::user::User,  super::config,  self::helper
```

### 1.5.4 Cargo.toml essentials

```toml
[package]
name = "my_app"
version = "0.1.0"
edition = "2024"            # language edition (compat. mechanism, not a version)
rust-version = "1.85"       # MSRV (minimum supported Rust version)

[dependencies]
serde = { version = "1", features = ["derive"] }
tokio = { version = "1", features = ["rt-multi-thread", "macros", "net", "time"] }
anyhow = "1"
thiserror = "2"

[dev-dependencies]          # only for tests/benches/examples
proptest = "1"
criterion = "0.5"

[features]
default = ["json"]
json = ["dep:serde_json"]
tls = ["dep:rustls"]

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "abort"             # optional: smaller/faster, no unwinding
debug = 1                   # keep line info for profiling
```

> Note: edition and crate versions evolve. Check `rustc --version`, `cargo --version`, and each crate's docs for what your toolchain accepts rather than copying version numbers blindly.

### 1.5.5 Semantic versioning and resolution

- `serde = "1"` means `^1.0.0` (any `1.x.y`, compatible updates). Cargo picks the newest compatible, records it in `Cargo.lock`.
- **Applications:** commit `Cargo.lock` for reproducible builds. **Libraries:** historically left out, but committing is increasingly accepted; CI should still test against latest deps.
- Two *incompatible* major versions of the same crate can coexist in one build (`foo 1.x` and `foo 2.x`). That causes confusing type mismatches (`foo::Error` from v1 is a different type than v2's).

### 1.5.6 Features (conditional compilation)

Features are **additive compile-time switches**.

```rust
#[cfg(feature = "json")]
pub fn to_json(&self) -> String { /* ... */ }

#[cfg(target_os = "linux")] fn platform() {}
#[cfg(debug_assertions)]     fn debug_only() {}
```

Rules of good feature design:
1. Features must be **additive**: enabling one should never *remove* functionality or break code. (Cargo **unifies** features across the dependency graph: if any crate enables `foo/x`, everyone gets it.)
2. Don't create mutually exclusive features; use runtime config or separate crates.
3. Keep `default` minimal for libraries; disable heavy defaults with `default-features = false`.

```
 app ──requires tokio[net]
 libA ─requires tokio[fs]        => the single tokio build has BOTH net and fs
 libB ─requires tokio[time]      => ...and time. Union of all requests.
```

### 1.5.7 Workspaces

```toml
# root Cargo.toml
[workspace]
members = ["crates/domain", "crates/infra", "crates/api", "crates/cli"]
resolver = "2"

[workspace.dependencies]          # single source of truth for versions
tokio = { version = "1", features = ["rt-multi-thread"] }
```
Member crates use `tokio = { workspace = true }`. Benefits: shared `target/` (faster builds), one lockfile, enforced boundaries (see §4).

### 1.5.8 Everyday Cargo commands

| Command | Purpose |
|---------|---------|
| `cargo new/init` | create project |
| `cargo check` | type-check only (fastest feedback) |
| `cargo build [--release]` | compile |
| `cargo run` | build and run |
| `cargo test` | run tests (unit, integration, doc tests) |
| `cargo bench` | benchmarks |
| `cargo doc --open` | generate docs |
| `cargo fmt` / `cargo clippy` | format / lint |
| `cargo tree [-d] [-i pkg]` | show dependency graph / duplicates / inverse deps |
| `cargo add/remove/update` | manage deps |
| `cargo expand` (extension) | show macro expansion |
| `cargo audit`, `cargo deny` (extensions) | security/licence checks |

### 1.5.9 Macros (awareness)

- **Declarative** (`macro_rules!`): pattern-based code generation. `vec!`, `println!`, `matches!`, `assert_eq!`.
- **Procedural**: functions over token streams. Three kinds: derive (`#[derive(Serialize)]`), attribute (`#[tokio::main]`), function-like (`sqlx::query!`).
- Macros run at compile time and can execute arbitrary code (build scripts and proc-macros too). That is a **supply-chain consideration** (see §6.3).

---

# 2. Memory and Type Design

## 2.1 Stack vs heap, and the cost of `clone` and allocation

### 2.1.1 The two regions

| | Stack | Heap |
|---|-------|------|
| Allocation | bump a pointer (a single instruction) | call the allocator (find a free block, bookkeeping, maybe a syscall) |
| Size | known at compile time | dynamic, can grow |
| Lifetime | tied to the function frame | until freed by its owner (`Drop`) |
| Locality | excellent (hot in cache) | scattered, pointer chasing |
| Thread | one per thread | shared across threads (allocator synchronizes) |
| Failure | stack overflow (deep recursion, giant arrays) | allocation failure (rare; usually aborts) |

```
 fn main() { let v = vec![1,2,3]; let n = 5; }

 STACK (main's frame)               HEAP
 +---------------------+
 | n  = 5              |
 | v  = (ptr,len=3,cap=3) --------> [1][2][3]
 +---------------------+
 `n` costs nothing to create. `v`'s buffer cost one allocator call.
```

### 2.1.2 What is where?

| Value | Stack part | Heap part |
|-------|-----------|-----------|
| `i32`, `f64`, `bool`, `char` | whole value | none |
| `[T; N]` | whole array (if it fits) | none |
| `&T`, `&mut T` | pointer (8 bytes) | none (points somewhere) |
| `&str`, `&[T]`, `&dyn Trait` | fat pointer (16 bytes) | none |
| `String`, `Vec<T>` | (ptr,len,cap) = 24 bytes | the buffer |
| `Box<T>` | pointer | the `T` |
| `Rc<T>`, `Arc<T>` | pointer | counts + the `T` |
| `HashMap` | header | table buckets |
| `struct` of the above | each field as above | per field |

A common misconception: "a struct is on the heap". No. **Where a value lives is decided by where you put it**, not by its type. `Box::new(s)` puts `s` on the heap; a plain local `let s = S{..}` is on the stack, even if `S` internally owns heap buffers.

### 2.1.3 Cost model of `clone`

`clone` produces a **deep, independent** copy. Cost is proportional to the owned data.

```
 let a = vec![String::from("x"); 1000];
 let b = a.clone();
   => 1 allocation for the Vec buffer
      + 1000 allocations (one per String)
      + 1000 memcpy's
   => ~1001 allocator calls. Not free!

 let c = Arc::clone(&arc_vec);     // increment an atomic counter. ~ns. No data copied.
```

| Operation | Rough cost |
|-----------|-----------|
| Move | memcpy of the value's stack size (few words) |
| `Copy` | same as move, but source remains valid |
| `Arc::clone` / `Rc::clone` | 1 atomic (Arc) or plain (Rc) increment |
| `String::clone` / `Vec<T: Copy>::clone` | 1 alloc + memcpy of N bytes |
| `Vec<String>::clone` | 1 + N allocs |
| `HashMap::clone` | rebuild, all keys/values cloned |

#### When is `clone` OK?

- Small data, once, not in a hot loop.
- Crossing a boundary where sharing isn't possible (moving data into a spawned thread/task).
- Clarity of a prototype. Then profile.

#### When it's a smell

- `.clone()` sprinkled to silence the borrow checker (you are hiding a design problem). Ask: should this take `&T`? Should this function consume `T` instead? Should I restructure ownership, or use indices/IDs?
- Cloning inside loops/iterators (`.iter().map(|x| x.clone())`): consider `.cloned()` only if truly needed, or borrow.
- Cloning large buffers to avoid lifetimes: consider `Arc<[u8]>`, `bytes::Bytes` (cheap clone, refcounted slice), or `Cow`.

### 2.1.4 `Cow<'a, B>`: clone on write

```rust
use std::borrow::Cow;
fn normalize(s: &str) -> Cow<str> {
    if s.contains('\t') { Cow::Owned(s.replace('\t', " ")) }   // allocate only if needed
    else { Cow::Borrowed(s) }                                   // zero-copy fast path
}
```

Great for APIs that *usually* return their input unchanged.

### 2.1.5 Avoiding allocation

- `Vec::with_capacity`, `String::with_capacity`.
- Reuse buffers: `buf.clear()` keeps capacity. Pass `&mut Vec<T>` to fill instead of returning a new `Vec` in hot loops.
- Small-vector optimization: `smallvec`, `arrayvec` (heap only when exceeding N).
- Arenas / bump allocators (`bumpalo`) for many short-lived objects freed together.
- Interning (`Arc<str>`, string interner) for repeated strings.
- Prefer `&[T]` / iterators to materialized `Vec`s.
- Swap the global allocator (`mimalloc`, `jemalloc`) when allocation-heavy; measure first.

### 2.1.6 Drop order and RAII

- Locals drop in **reverse declaration order**.
- Struct fields drop in **declaration order**.
- `std::mem::drop(x)` forces an early drop; `mem::forget` leaks (safe, but rarely wanted).
- `mem::take`, `mem::replace`, `mem::swap` let you move out of a `&mut` borrow by leaving a valid replacement behind. Essential for state machines.

```rust
use std::mem;
fn reset(buf: &mut Vec<u8>) -> Vec<u8> { mem::take(buf) }  // returns contents, leaves empty Vec
```

---

## 2.2 `Box`, `Rc`, `Arc`, `RefCell`, `Mutex`: when each is justified

This is a **decision tree**, not a menu. Default to plain owned values and references. Reach for these only with a concrete reason.

```
 Do you need heap allocation or indirection?
  |
  +-- single owner, just need heap / recursion / dyn / large value --> Box<T>
  |
  +-- need MULTIPLE OWNERS of the same value?
        |
        +-- single thread --------------------------------------------> Rc<T>
        +-- across threads -------------------------------------------> Arc<T>
              |
              +-- also need to MUTATE through the shared handle?
                    |
                    +-- single thread: Rc<RefCell<T>>   (runtime borrow check)
                    +-- multi thread : Arc<Mutex<T>>  or Arc<RwLock<T>>
                    +-- just a counter/flag: Arc<AtomicXxx>
```

### 2.2.1 `Box<T>`: single-owner heap pointer

Justified when:
1. **Recursive types** need a known size:
   ```rust
   enum List { Cons(i32, Box<List>), Nil }
   ```
   Without `Box`, `List` would be infinitely sized.
2. **Trait objects**: `Box<dyn Trait>`.
3. **Large values** you want to move cheaply (moving a `Box` copies one pointer) or keep off a small stack.
4. **Transferring ownership across an FFI or API boundary** (`Box::into_raw` / `from_raw`).
5. **Shrinking enum size** by boxing a rarely-used large variant (clippy's `large_enum_variant`).

```
 Box<T>:   stack [ptr] ───► heap [ T ]      freed when the Box is dropped
```
Cost: one allocation, one pointer indirection. Not justified for small `Copy` data.

### 2.2.2 `Rc<T>` / `Arc<T>`: shared ownership via reference counting

```
 let a = Rc::new(String::from("shared"));
 let b = Rc::clone(&a);
 let c = Rc::clone(&a);

 a ─┐                  heap: RcBox
 b ─┼───────────────►  +-----------------+
 c ─┘                  | strong = 3      |
                       | weak   = 0      |
                       | value: "shared" |
                       +-----------------+
 Value dropped when strong hits 0.
```

| | `Rc<T>` | `Arc<T>` |
|---|--------|---------|
| Thread-safe | **No** (`!Send`, `!Sync`) | Yes (atomic counters) |
| Clone cost | non-atomic increment | atomic increment (slower, esp. under contention) |
| Use | single-threaded graphs, UI trees, parsers | sharing across threads/tasks |

- They give **shared, immutable** access (`&T`). To mutate you need interior mutability (below) or `Rc::get_mut`/`Arc::make_mut` (clone-on-write when uniquely owned vs shared).
- **Reference cycles leak**: `A -> B -> A` never reaches count 0. Break cycles with `Weak<T>` (non-owning pointer; `upgrade()` returns `Option<Rc<T>>`). Typical use: parent pointer in a tree (children own via `Rc`, child points to parent via `Weak`).

```
 Tree with parent back-pointers:
   Parent ──Rc──► Child
   Parent ◄─Weak─ Child        (Weak doesn't keep Parent alive => no cycle)
```

When `Arc` is justified: genuinely shared read-mostly data across tasks (config, connection pool handle, caches, shared state). When it is a smell: used everywhere "so the borrow checker stops complaining". Consider whether message passing or restructuring ownership is cleaner.

### 2.2.3 Interior mutability: `Cell`, `RefCell`, `Mutex`, `RwLock`, atomics

Normally mutation needs `&mut`. **Interior mutability** lets you mutate behind a shared `&`, moving the exclusivity check from compile time to runtime (or to hardware atomics).

| Type | Threads | Check | Access | Cost / failure mode |
|------|---------|-------|--------|---------------------|
| `Cell<T>` | single | none needed | get/set by copy/move (T: Copy or via replace/take) | zero overhead |
| `RefCell<T>` | single | **runtime borrow counter** | `borrow()`, `borrow_mut()` | **panics** on violation (`BorrowMutError`) |
| `Mutex<T>` | multi | OS/futex lock | `lock()` -> guard | blocks; can deadlock; poisoning |
| `RwLock<T>` | multi | lock | many readers or one writer | writer starvation, costlier than Mutex when contended |
| `Atomic*` | multi | hardware | load/store/fetch_add/CAS | lock-free; memory-ordering subtleties |
| `OnceCell`/`OnceLock`/`LazyLock` | single/multi | once | init-once lazy values | |

```rust
use std::cell::RefCell;
use std::rc::Rc;

let shared = Rc::new(RefCell::new(vec![1]));
let other = Rc::clone(&shared);
other.borrow_mut().push(2);          // mutate via shared handle
println!("{:?}", shared.borrow());   // [1, 2]

// PANICS at runtime: two overlapping mutable borrows
// let a = shared.borrow_mut(); let b = shared.borrow_mut();
```

`RefCell` justification: single-threaded structures where static borrow rules are too rigid (graphs, observers, mock objects in tests, caches inside `&self` methods). If you find `Rc<RefCell<...>>` everywhere, you've probably recreated GC-style object graphs. Consider an **arena with indices** (`Vec<Node>` + `NodeId(usize)`) instead: faster, no refcounts, no cycles.

```
 Arena pattern (often better than Rc<RefCell<Node>>):
 nodes: Vec<Node>        Node { parent: Option<NodeId>, children: Vec<NodeId>, data }
 NodeId(usize) is Copy; no lifetimes, no refcounts, cache-friendly, easy to serialize.
```

### 2.2.4 `Mutex<T>` semantics

```rust
use std::sync::{Arc, Mutex};
let counter = Arc::new(Mutex::new(0));
{
    let mut guard = counter.lock().unwrap();   // blocks until acquired
    *guard += 1;
}                                              // guard dropped -> unlocked (RAII)
```

- The data lives **inside** the mutex; you cannot touch it without locking. Rust's type system makes "forgot to lock" impossible.
- **Poisoning:** if a thread panics while holding the guard, the mutex is marked poisoned; `lock()` returns `Err(PoisonError)`. You may recover with `into_inner()` if the data is still consistent, or propagate. (`parking_lot::Mutex` doesn't poison.)
- Keep critical sections **short**. Don't do I/O, sleeps, or call unknown callbacks while holding a lock.
- Prefer `Arc<Mutex<T>>` only for *state* that really is shared. For work distribution prefer channels.

### 2.2.5 Choosing quickly (cheat sheet)

| Situation | Reach for |
|-----------|-----------|
| One owner, no sharing | plain value, `&`, `&mut` |
| Recursive enum/struct | `Box` |
| Heterogeneous collection / plugin | `Box<dyn Trait>` |
| Single-threaded shared ownership | `Rc<T>` |
| Single-threaded shared + mutable | `Rc<RefCell<T>>` (or arena + indices) |
| Cross-thread shared read-only | `Arc<T>` |
| Cross-thread shared mutable | `Arc<Mutex<T>>`, `Arc<RwLock<T>>` |
| Shared counter/flag | `Arc<AtomicUsize>` / `AtomicBool` |
| Shared mutable in async, lock held across `.await` | `tokio::sync::Mutex` (see §3) or, better, an actor/channel |
| Cheap shared byte buffer | `bytes::Bytes` |
| Lazily initialized global | `OnceLock`/`LazyLock` |

---

## 2.3 Using types to make invalid states impossible

> "Parse, don't validate." Turn unstructured data into a type that *can only represent valid states*, once, at the boundary. Everything downstream then needs no re-checking.

### 2.3.1 Principle

The compiler is a free, tireless reviewer. Encode rules in types so violating them is a **compile error**, not a runtime bug or a code review comment.

```
 weak design:    fn send(to: String, subject: String, body: String, ...)
                 (any string, any order, easy to swap `to` and `subject`)

 strong design:  fn send(to: EmailAddress, subject: Subject, body: Body)
                 (distinct types; EmailAddress can only be built via validation)
```

### 2.3.2 Technique 1: Newtypes

```rust
pub struct UserId(u64);
pub struct OrderId(u64);

fn cancel(order: OrderId, by: UserId) {}
// cancel(user_id, order_id);  // COMPILE ERROR: swapped arguments caught
```
Zero runtime cost (same layout as `u64`). Use for IDs, units (`Meters`, `Seconds`), money, validated strings.

### 2.3.3 Technique 2: Smart constructors (validated types)

```rust
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Email(String);                 // field is private!

#[derive(Debug, thiserror::Error)]
#[error("invalid email: {0}")]
pub struct EmailError(String);

impl Email {
    pub fn parse(s: &str) -> Result<Self, EmailError> {
        if s.contains('@') && s.len() <= 254 { Ok(Self(s.to_owned())) }
        else { Err(EmailError(s.to_owned())) }
    }
    pub fn as_str(&self) -> &str { &self.0 }
}
```
Because the field is private and the only constructor validates, **every `Email` in the program is valid by construction**. (Real email validation is more nuanced; the pattern is the point.)

### 2.3.4 Technique 3: Enums instead of flags and `Option` soup

Bad:
```rust
struct Connection {
    state: String,                 // "connecting" | "connected" | "closed"
    socket: Option<Socket>,        // Some only when connected... hopefully
    error: Option<String>,         // Some only when failed... hopefully
}
```
Illegal combinations (state="closed" with a socket) are representable.

Good:
```rust
enum Connection {
    Connecting { started: Instant },
    Connected  { socket: Socket, since: Instant },
    Failed     { error: ConnError },
    Closed,
}
```
Now a `socket` exists **only** in the `Connected` variant. `match` forces you to handle each state.

Rule: **make the number of representable states equal to the number of valid states.** If `bool` x `bool` x `Option` yields more combos than real cases, use an enum.

### 2.3.5 Technique 4: Typestate pattern

Encode the *state machine* in the type parameter so methods only exist in the right state. Illegal transitions don't compile.

```rust
use std::marker::PhantomData;

struct Open;  struct Closed;

struct Door<State> { _s: PhantomData<State> }

impl Door<Closed> {
    fn new() -> Self { Door { _s: PhantomData } }
    fn open(self) -> Door<Open> { Door { _s: PhantomData } }   // consumes self!
}
impl Door<Open> {
    fn close(self) -> Door<Closed> { Door { _s: PhantomData } }
    fn walk_through(&self) {}
}
// Door::<Closed>::new().walk_through();   // COMPILE ERROR: no such method on Closed
```

```
   Door<Closed> ──open(self)──► Door<Open>
        ▲                          │
        └────────close(self)───────┘
 Methods consume `self`, so you cannot keep using the old state.
 `PhantomData<S>` is zero-sized: the state exists only at compile time.
```

Real-world uses: HTTP request builders ("headers set before body"), protocol handshakes, file handles, database transactions (`Tx<Active>` -> `commit(self)` -> `Tx<Committed>`).

### 2.3.4b Technique 5: Builder pattern with required fields

```rust
let server = ServerBuilder::new()
    .addr("0.0.0.0:8080".parse()?)   // required
    .timeout(Duration::from_secs(5)) // optional with default
    .build()?;                       // validates and returns Result<Server, ConfigError>
```
Combine with typestate to make required fields compile-time enforced (`ServerBuilder<NoAddr>` -> `.addr(..)` -> `ServerBuilder<HasAddr>`; `build()` only on `HasAddr`).

### 2.3.6 Technique 6: Non-empty / bounded / sorted wrappers

```rust
pub struct NonEmptyVec<T> { head: T, tail: Vec<T> }  // first() can never fail
pub struct Percent(u8);                                // 0..=100 enforced in new()
```
`std::num::NonZeroU32` is the standard-library version: `Option<NonZeroU32>` is 4 bytes thanks to niche optimization.

### 2.3.7 Technique 7: Make states "unforgeable" with sealed traits / private fields

- Private fields + `#[non_exhaustive]` stop outside code from constructing values or exhaustively matching on types you want to extend.
- **Sealed trait** pattern: a public trait that only your crate can implement (via a private supertrait), preserving your freedom to add methods.

### 2.3.8 Technique 8: Lifetimes and borrowing as capabilities

A `&mut Connection` proves exclusive access. A guard type (`MutexGuard`, a `Transaction<'conn>` that borrows the connection) proves "you hold the lock / are in a transaction", and releasing happens automatically on drop.

### 2.3.9 Design checklist

- [ ] Can any function parameter be confused with another of the same primitive type? -> newtype.
- [ ] Is there a string/int that is really a closed set? -> enum.
- [ ] Do `Option`/`bool` fields only make sense in some combinations? -> enum with data in variants.
- [ ] Is validation repeated in many places? -> smart constructor, validate once at the boundary.
- [ ] Is there an ordering ("must call A before B")? -> typestate or consuming methods.
- [ ] Are struct fields public when invariants exist? -> make them private.

---

# 3. Concurrency and Async

## 3.1 `Send`, `Sync`, threads, channels, locks, atomics

### 3.1.1 The concurrency promise

Rust guarantees **no data races** in safe code. A data race = two threads access the same memory concurrently, at least one writes, with no synchronization. Rust prevents it using the same aliasing-XOR-mutability rule, extended across threads via two marker traits.

### 3.1.2 `Send` and `Sync`

| Trait | Meaning | Mnemonic |
|-------|---------|----------|
| `T: Send` | Ownership of a `T` may be **moved to another thread** | "can be sent" |
| `T: Sync` | `&T` may be **shared between threads** (`&T: Send`) | "can be shared" |

Both are **auto traits**: derived automatically from field types, unless you opt out.

```
 Type              Send   Sync    Why
 i32, String, Vec   yes    yes
 Rc<T>              NO     NO     non-atomic refcount: races if cloned on two threads
 Arc<T>             yes*   yes*   atomic refcount (*if T: Send + Sync)
 Cell/RefCell<T>    yes*   NO     unsynchronized interior mutability
 Mutex<T>           yes*   yes*   (*T: Send) makes shared mutation safe
 MutexGuard<T>      NO     yes    must be unlocked on the thread that locked it (on most platforms)
 raw pointers       NO     NO     compiler can't reason about them
 *const T wrappers  you decide with `unsafe impl Send/Sync` (a promise you must uphold)
```

`thread::spawn` requires `F: FnOnce() + Send + 'static` and `F::Output: Send + 'static`. That is why `Rc` won't compile into a thread: the compiler sees `Rc: !Send`.

> Implementing `Send`/`Sync` manually with `unsafe impl` is a *promise to the compiler*. Wrong promises create data races. Treat as expert territory (§7).

### 3.1.3 Threads

```rust
use std::thread;

let handles: Vec<_> = (0..4).map(|i| {
    thread::spawn(move || {          // move: closure owns i, must be 'static
        i * i
    })
}).collect();

let results: Vec<i32> = handles.into_iter().map(|h| h.join().unwrap()).collect();
```

- `join()` waits and returns `Result` (an `Err` means the thread panicked).
- **Scoped threads** (`thread::scope`) let threads **borrow** local data because the scope guarantees they finish first, removing the `'static` requirement:

```rust
let mut data = vec![1, 2, 3, 4];
thread::scope(|s| {
    let (a, b) = data.split_at_mut(2);          // disjoint &mut slices
    s.spawn(|| a.iter_mut().for_each(|x| *x *= 2));
    s.spawn(|| b.iter_mut().for_each(|x| *x += 10));
});                                              // both joined here
```

Each OS thread costs real memory (stack, typically megabytes of reserved virtual space) and scheduler overhead. For CPU-bound parallelism use a **thread pool** (`rayon`). For massive I/O concurrency use **async**.

```
 rayon: data-parallel iterators with work stealing
   let sum: i64 = v.par_iter().map(|x| heavy(x)).sum();
 Core 0 [task][task][task]     <- each worker has a deque
 Core 1 [task][task]  ---steal--->  idle workers steal from busy ones
```

### 3.1.4 Message passing (channels)

> "Do not communicate by sharing memory; share memory by communicating."

```rust
use std::sync::mpsc;
let (tx, rx) = mpsc::channel();            // multi-producer, single-consumer
for id in 0..3 {
    let tx = tx.clone();
    thread::spawn(move || { tx.send(format!("worker {id}")).unwrap(); });
}
drop(tx);                                   // IMPORTANT: drop the original sender
for msg in rx { println!("{msg}"); }        // ends when all senders are dropped
```

```
  producers                    consumer
  [tx1] --\
  [tx2] ---+--> [ queue ] ---> [rx]    recv() blocks when empty
  [tx3] --/                             returns Err when all tx dropped
```

Channel flavors:
- **Unbounded** (`mpsc::channel`): sender never blocks; memory can grow without limit -> **no backpressure**. A fast producer + slow consumer = OOM.
- **Bounded** (`mpsc::sync_channel(n)`, `tokio::sync::mpsc::channel(n)`, `crossbeam::bounded`): sender blocks/awaits when full -> **backpressure**. Prefer bounded in production.
- Crates: `crossbeam-channel` (MPMC, select), `flume`, and Tokio's `mpsc`, `oneshot` (single value), `broadcast` (fan-out), `watch` (latest value).

Ownership flows through channels: sending *moves* the value, so the sender can't touch it afterward. That's how you transfer work safely.

### 3.1.5 Locks

```rust
use std::sync::{Arc, Mutex, RwLock};

let cache: Arc<RwLock<HashMap<String, String>>> = Arc::new(RwLock::new(HashMap::new()));
// many readers
let r = cache.read().unwrap();  let v = r.get("k");  drop(r);
// one writer
cache.write().unwrap().insert("k".into(), "v".into());
```

Lock hygiene rules:
1. **Hold locks for the shortest time.** Compute outside, lock to read/write.
2. **Never hold a lock while doing I/O, sleeping, or calling untrusted code.**
3. **Lock ordering:** if you ever hold two locks, always acquire in a globally consistent order (see deadlocks).
4. Prefer **one coarse lock** that's obviously correct over many fine-grained locks, until profiling says otherwise.
5. Consider **sharding** (`dashmap`, array of `Mutex`es indexed by hash) when contention is the bottleneck.
6. `Condvar` pairs with a `Mutex` for "wait until condition": always loop on the condition (spurious wakeups).

### 3.1.6 Atomics and memory ordering

Atomics are lock-free operations on single words: `AtomicBool`, `AtomicUsize`, `AtomicI64`, `AtomicPtr`...

```rust
use std::sync::atomic::{AtomicUsize, Ordering};
static HITS: AtomicUsize = AtomicUsize::new(0);
HITS.fetch_add(1, Ordering::Relaxed);
```

**Memory orderings** control what other memory operations may be reordered around the atomic op (by the compiler *and* the CPU):

| Ordering | Guarantee | Typical use |
|----------|-----------|-------------|
| `Relaxed` | atomicity only, no ordering with other memory | counters, statistics |
| `Acquire` (loads) | later reads/writes can't move before this load | take a lock, read "ready" flag |
| `Release` (stores) | earlier reads/writes can't move after this store | publish data, release a lock |
| `AcqRel` | both (read-modify-write ops) | `fetch_*`, CAS on lock/refcount |
| `SeqCst` | single global total order for all SeqCst ops | when you can't justify weaker; simplest to reason about |

The canonical **publish/consume** pattern:

```
 Thread A (producer)                   Thread B (consumer)
 data = 42;              (plain)
 READY.store(true, Release);  ─────►  while !READY.load(Acquire) {}
                                       assert_eq!(data, 42);   // guaranteed visible
 Release/Acquire pair creates a "happens-before" edge.
```

Guidance: **use `SeqCst` unless you can prove weaker is correct**. Use higher-level tools (`Mutex`, channels, `Arc`) in preference to hand-rolled lock-free structures. Lock-free code is a place to call an expert, test with `loom` (model checker for concurrency) and Miri.

Also know: **ABA problem**, **false sharing** (two hot atomics on the same cache line; pad with `crossbeam::CachePadded`), and that `compare_exchange` loops (CAS) are the building block of lock-free algorithms.

### 3.1.7 Threading decision guide

```
 CPU-bound, divide data?          -> rayon / scoped threads
 Pipeline of stages?              -> threads + bounded channels
 Shared state with invariants?    -> Arc<Mutex<State>> (short critical sections)
 Single counter/flag?             -> atomic
 Thousands of mostly-waiting I/O? -> async (next section)
```

---

## 3.2 `async`/`await` and Tokio

### 3.2.1 Why async

A thread per connection doesn't scale to tens of thousands of mostly-idle sockets (memory, context switches). **Async** lets a small pool of OS threads run **many tasks**, switching a task out when it would wait (I/O, timer), at **`.await` points**.

```
 Threads model:         Async model:
 conn1 -> thread1       conn1 ┐
 conn2 -> thread2       conn2 ├─ tasks multiplexed onto
 ...                    conn3 ┤   N worker threads
 conn10k -> thread10k   ...  ┘   (each task = small state machine on the heap)
```

### 3.2.2 What `async fn` really is

`async fn foo() -> T` returns an anonymous value implementing `Future<Output = T>`. The compiler transforms the body into a **state machine** enum; each `.await` is a suspension point and the locals that live across it are stored in that struct.

```rust
trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}
enum Poll<T> { Ready(T), Pending }
```

Critical facts:

1. **Futures are lazy.** Calling an `async fn` does *nothing* until the future is polled (awaited or spawned). Creating and dropping an un-awaited future silently does nothing (compiler warns `unused_must_use`).
2. **Polling is cooperative.** A task runs until it returns `Pending` at an `.await` (or finishes). If it never awaits (CPU loop, blocking call), it **monopolizes the worker thread**.
3. **Waker**: when a future returns `Pending`, it registers `cx.waker()` with whatever will make progress possible (epoll/kqueue/IOCP, a timer). When ready, the waker tells the executor "poll this task again".
4. **`Pin`** guarantees the state machine won't be moved in memory after first poll, because it may contain self-references (a reference to its own local across an await). `Pin<Box<dyn Future>>` is the type-erased boxed form.

```
 Executor loop (simplified)

   +----------------------------------------------------+
   | ready queue: [task A][task C]                      |
   |                                                    |
   | pop A -> poll(A)                                   |
   |           ├─ Ready(v)  -> task done                |
   |           └─ Pending   -> A's waker registered with|
   |                           the reactor (epoll)      |
   |                                                    |
   | Reactor (epoll/kqueue/io_uring): socket readable   |
   |    -> wake(A) -> push A back on ready queue        |
   +----------------------------------------------------+
```

```
 Async fn state machine (conceptual)

 async fn fetch(url) -> Data {
     let conn = connect(url).await;     // state 0 -> suspend point 1
     let resp = conn.get().await;       // state 1 -> suspend point 2
     parse(resp)                        // state 2 -> done
 }
 enum FetchState { Start(url), AwaitConnect{fut}, AwaitGet{conn, fut}, Done }
 Locals alive across an .await become fields => they bloat the future's size.
```

### 3.2.3 Tokio runtime architecture (real structure)

```
                       #[tokio::main]  /  Runtime::new()
                               |
        +----------------------+------------------------+
        |                      |                        |
  +-----v------+      +--------v---------+     +--------v---------+
  | Worker     |      | Worker           | ... | Worker           |   multi-thread
  | thread 1   |      | thread 2         |     | thread N         |   scheduler
  | local queue|<--+  | local queue      |     | local queue      |   (N = cores)
  +-----^------+   |  +--------^---------+     +--------^---------+
        |   work   |           |   work-stealing        |
        +---stealing-----------+------------------------+
                        |        global injection queue (spawn from outside)
                        |
        +---------------v------------------+
        |  I/O driver (mio: epoll/kqueue)  |  readiness events -> wake tasks
        |  Timer wheel                     |  sleep/timeout -> wake tasks
        |  Signal driver                   |
        +----------------------------------+
        +----------------------------------+
        |  Blocking thread pool            |  spawn_blocking / fs ops
        |  (grows up to a limit)           |  for work that MUST block
        +----------------------------------+
```

- **Multi-thread scheduler** (default): work-stealing; tasks may move between worker threads at `.await` points, hence `tokio::spawn` requires `Future: Send + 'static`.
- **Current-thread scheduler** (`flavor = "current_thread"`): single thread, tasks need not be `Send` (use `LocalSet`). Good for tests, simple tools, or thread-per-core designs.

Basic usage:

```rust
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let listener = tokio::net::TcpListener::bind("0.0.0.0:8080").await?;
    loop {
        let (socket, addr) = listener.accept().await?;
        tokio::spawn(async move {                 // one lightweight task per connection
            if let Err(e) = handle(socket).await { tracing::warn!(%addr, "conn error: {e}"); }
        });
    }
}
```

### 3.2.4 Tasks and concurrency primitives

| Tool | Purpose |
|------|---------|
| `tokio::spawn(fut)` | run a future as an independent task; returns `JoinHandle<T>` |
| `.await` on a future | run sequentially within the current task |
| `tokio::join!(a, b)` | run futures **concurrently in the same task**; wait for all |
| `tokio::try_join!` | same, but return early on first `Err` |
| `tokio::select!` | wait for the **first** of several futures; **drops the rest** (cancellation!) |
| `JoinSet` | manage a dynamic set of spawned tasks, join as they complete |
| `futures::stream` / `StreamExt` | async iterators (`buffer_unordered(n)` for bounded concurrency) |
| `tokio::time::{sleep, timeout, interval}` | time |
| `tokio::sync::{mpsc, oneshot, broadcast, watch, Mutex, RwLock, Semaphore, Notify, Barrier}` | async-aware sync |
| `tokio::task::spawn_blocking` | run blocking/CPU code on the blocking pool |
| `tokio_util::sync::CancellationToken` | cooperative cancellation signal |

Sequential vs concurrent:

```rust
let a = fetch_a().await;          // waits for a, THEN starts b
let b = fetch_b().await;

let (a, b) = tokio::join!(fetch_a(), fetch_b());   // both in flight at once
```

Bounded concurrency over many items:

```rust
use futures::stream::{self, StreamExt};
let results: Vec<_> = stream::iter(urls)
    .map(|u| async move { fetch(u).await })
    .buffer_unordered(16)             // at most 16 in flight => backpressure
    .collect().await;
```

### 3.2.5 Async Mutex vs std Mutex

- `std::sync::Mutex`: fine in async code **if you never hold the guard across an `.await`** and the critical section is tiny. Often *faster* than `tokio::sync::Mutex`.
- `tokio::sync::Mutex`: its guard is `Send` and may be held across `.await`; locking is `async` (yields instead of blocking the thread). Use when you must await while holding it. It is slower, and holding across awaits is still a design smell.
- Often better: **don't share the state at all**. Give it to one task (an **actor**) and talk to it with an `mpsc` channel + `oneshot` replies.

```
 Actor pattern
   handler tasks ──Command(msg, oneshot_tx)──► [mpsc] ──► state-owning task
        ▲                                                       │
        └──────────── oneshot reply ◄───────────────────────────┘
 State is owned by ONE task: no locks, no races, easy invariants.
```

---

## 3.3 Deadlocks, blocking inside async, cancellation, holding locks across `.await`

These are the **four classic production failures** in concurrent Rust. Learn to recognize each.

### 3.3.1 Deadlock

A cycle where each party waits for something another holds.

```
 Thread 1: lock(A) ───────► wants B
                 ▲              │
                 │ holds        │ blocked
 Thread 2: lock(B) ───────► wants A        => both wait forever
```

Rust does **not** prevent deadlocks (they are safe, just bad). Causes and cures:

| Cause | Prevention |
|-------|-----------|
| Inconsistent lock order | global lock ordering; wrap multiple locks in one struct under one lock |
| Re-locking a non-reentrant `Mutex` you already hold (same thread) | restructure; pass the guard/data down instead of re-locking |
| Holding lock while calling code that takes the same lock (callbacks) | collect data under the lock, release, then call out |
| Channel cycles (A waits on B's reply while B waits on A) | bounded channels + design acyclic flows; use timeouts |
| `RwLock` upgrade (read -> write while holding read) | release read first; or use a Mutex |
| Waiting on a `join` of a task that needs the current thread | avoid blocking waits on the runtime's own threads |

Debugging tools: `parking_lot`'s deadlock detection feature, thread dumps (`gdb`/`rust-gdb` `thread apply all bt`), `tokio-console` (shows stuck tasks), `loom`.

Always add **timeouts** at boundaries: a deadlock with no timeout is an outage with no signal.

### 3.3.2 Blocking inside async code

Async tasks must **yield quickly**. Anything that blocks a worker thread (std `thread::sleep`, blocking file/DB/network calls, heavy CPU, `std::sync::Mutex` held long, `reqwest::blocking`) **stalls every other task on that worker**.

```
 Worker thread 1:  [task A: std::thread::sleep(5s) .........................]
                    tasks B, C, D queued on this worker can't run for 5 seconds
 (work-stealing helps a little, but with many blockers all workers freeze)
```

Symptoms: latency spikes, timeouts of unrelated requests, low CPU while throughput collapses.

Fixes:

```rust
// BAD
async fn handler() { std::thread::sleep(Duration::from_secs(1)); }
// GOOD
async fn handler() { tokio::time::sleep(Duration::from_secs(1)).await; }

// BAD: CPU-heavy hashing/compression/parsing inside async
// GOOD: offload
let digest = tokio::task::spawn_blocking(move || expensive_hash(data)).await?;
// For big CPU jobs, consider rayon + a oneshot channel back.
```

Rules of thumb:
- If a poll takes longer than roughly **10-100 microseconds** of pure CPU without yielding, think about offloading.
- Use async-native versions: `tokio::fs`, `tokio::net`, `sqlx`, `reqwest` (async), `tokio::process`.
- A long CPU loop inside async: insert `tokio::task::yield_now().await` periodically or move to `spawn_blocking`.
- Detect with `tokio-console`, `tokio-metrics`, and runtime flags/tracing warnings for slow polls.

### 3.3.3 Holding a lock across `.await`

Two distinct problems:

**(a) Compile error (`Send`):** a `std::sync::MutexGuard` is `!Send`. If it lives across an `.await` in a `tokio::spawn`ed future, the future isn't `Send`, and you get a famously long error message ("future cannot be sent between threads safely... `MutexGuard` is not `Send`").

```rust
// BAD
async fn bad(m: Arc<std::sync::Mutex<Vec<u8>>>) {
    let mut g = m.lock().unwrap();
    g.push(1);
    some_io().await;          // guard still alive across await
}

// GOOD: shrink the scope so the guard drops before awaiting
async fn good(m: Arc<std::sync::Mutex<Vec<u8>>>) {
    { let mut g = m.lock().unwrap(); g.push(1); }   // guard dropped here
    some_io().await;
}
```

**(b) Runtime deadlock / convoy:** even with `tokio::sync::Mutex` (whose guard *is* `Send`), holding it across a slow `.await` means every other task needing the lock waits for that I/O. If the awaited operation (indirectly) needs the same lock, **you deadlock**.

```
 Task 1: lock(M).await ─ holds ─► .await network (slow)
 Task 2:        lock(M).await  ── parked, waiting for Task 1
 Task 3:        lock(M).await  ── parked ...     => serialized, or deadlocked if cyclic
```
Cures: copy what you need out of the lock and release before awaiting; or move to the actor pattern; or restructure so the lock protects only quick, synchronous state changes.

### 3.3.4 Cancellation (the subtle one)

In Rust async, **cancellation = dropping the future**. A future that is dropped simply stops at its last `.await`; no further code runs except `Drop` impls of live locals. This happens when:

- `select!` picks one branch and drops the others.
- `tokio::time::timeout(d, fut)` elapses and drops `fut`.
- `JoinHandle::abort()` is called.
- The task or runtime is shut down, or a parent future is dropped (client disconnect cancels a request handler in many frameworks).

```
 async fn transfer() {
     debit(a).await;        // (1) money leaves A
     credit(b).await;       // (2) <-- if cancelled right here, money vanished!
 }
```

**Cancel safety**: a future is *cancel-safe* if dropping it at any `.await` leaves no corrupted/half-done state and (for `select!` use) loses no data. Examples:

| Cancel-safe | NOT cancel-safe (check docs) |
|-------------|------------------------------|
| `mpsc::Receiver::recv()` (no message lost if dropped before completion) | A hand-written read loop accumulating into a local buffer: buffer lost on cancel |
| `sleep`, `oneshot::recv` | `AsyncWriteExt::write_all` mid-way (partial write) |
| `TcpListener::accept` | multi-step "debit then credit" sequences |

Defensive strategies:
1. **Don't put multi-step state mutations directly in cancellable futures.** Spawn them as their own task (`tokio::spawn`) so they run to completion regardless of the caller being dropped, then await the `JoinHandle` (note: dropping a `JoinHandle` *detaches*, it doesn't cancel).
2. **Use transactions** (database) so partial work rolls back automatically (RAII guard rolls back on drop).
3. **Make operations idempotent** so retries are safe (idempotency keys).
4. Use `Drop` guards for cleanup, but remember `Drop` is synchronous (cannot `.await`).
5. In `select!` loops, keep the long-lived future outside the loop (`tokio::pin!`) and use `&mut fut` so it isn't recreated/cancelled each iteration.
6. **Graceful shutdown**: pass a `CancellationToken`; tasks `select!` on `token.cancelled()` and clean up deliberately; main awaits all tasks (`JoinSet`) with an overall timeout.

```rust
tokio::select! {
    res = do_work() => handle(res),
    _ = token.cancelled() => { cleanup().await; }
}
```

### 3.3.5 Other async hazards worth knowing

- **Unbounded `tokio::spawn` fan-out**: spawning a task per item with no limit -> memory blowup. Use `Semaphore`, `buffer_unordered`, or bounded channels.
- **Forgotten `.await`**: future never runs (warning). Detached tasks with errors silently ignored: always handle `JoinHandle` results or log inside the task.
- **Large futures**: big locals held across `.await` make big state machines; `Box::pin` big sub-futures; watch the stack.
- **`async fn` in traits** is supported in modern Rust (stable since 1.75), but for `dyn` dispatch you still need boxing (the `async-trait` crate or manual `Pin<Box<dyn Future>>`). Returned futures from trait methods may not be `Send` unless specified; check the bounds your executor needs.
- **Recursion** in `async fn` requires boxing the recursive future.
- **Mixing runtimes** (Tokio vs async-std/smol) in one program: avoid; ecosystem crates assume Tokio.
- **Timeouts everywhere** on network calls; there is no default timeout.

### 3.3.6 Concurrency review checklist

- [ ] Every channel bounded (or justified unbounded)?
- [ ] Any `std` blocking calls inside `async fn`?
- [ ] Any guard alive across `.await`?
- [ ] Lock order documented if >1 lock?
- [ ] Is each spawned task's result/error observed?
- [ ] What happens if this future is dropped at each `.await`?
- [ ] Shutdown path defined (token + join with timeout)?
- [ ] Timeouts on all external I/O?
- [ ] Is `Arc<Mutex<_>>` truly needed, or would an owner task + channel be simpler?

---

# 4. Architecture

## 4.1 Module and crate boundaries, trait-based interfaces, API design

### 4.1.1 Why boundaries matter more in Rust

In Rust a **crate is the unit of compilation, versioning, and (via the orphan rule) coherence**. Crate boundaries therefore give you:

- **Enforced dependency direction.** Cargo forbids dependency cycles between crates; modules inside one crate can be tangled freely. Crates make "domain must not depend on infrastructure" a *compile error*.
- **Parallel and incremental compilation.** Smaller crates rebuild less.
- **Visibility control.** `pub` at a crate root is your public API; everything else is hidden.

Cost: more `Cargo.toml` files, more `pub` plumbing, cross-crate generics inline less easily (unless `#[inline]` or LTO), and more ceremony. Start with **one crate + well-designed modules**, split into a workspace when a boundary is *real* (stable interface, separate deployability, compile time pain, enforcing a rule).

### 4.1.2 Layering: dependency direction

The most reliable architecture is **dependencies point inward** toward the domain (hexagonal / ports-and-adapters / clean architecture).

```
                        +---------------------------+
                        |       app (binary)        |  composition root:
                        |  main.rs, config, wiring  |  builds concrete types,
                        +-----+----------+----------+  injects them
                              |          |
              depends on      |          |   depends on
                  +-----------v--+    +--v-------------+
                  |  api / adapters|  |  infra adapters |
                  |  (HTTP, gRPC,  |  |  (Postgres,     |
                  |   CLI)         |  |   Redis, S3)    |
                  +-------+--------+  +--------+--------+
                          |                    |
                          |  both depend on    |
                          v                    v
                      +-------------------------------+
                      |   application / services      |  use cases, orchestration
                      |   (uses PORT traits)          |
                      +---------------+---------------+
                                      |
                                      v
                      +-------------------------------+
                      |           domain              |  entities, value objects,
                      |  pure logic, no I/O, no async |  invariants, domain errors,
                      |  defines PORT traits          |  trait interfaces (ports)
                      +-------------------------------+

   Arrows = "depends on" (compile-time). Infra implements the traits that
   the domain/application layer DEFINES. The domain knows nothing about SQL or HTTP.
```

### 4.1.3 A concrete workspace layout

```
 shop/
 ├── Cargo.toml                    # [workspace]
 ├── Cargo.lock
 ├── crates/
 │   ├── shop-domain/              # pure: types, rules, port traits. deps: thiserror, (serde optional)
 │   │   └── src/{lib.rs, order.rs, money.rs, ports.rs, error.rs}
 │   ├── shop-app/                 # use cases (services). deps: shop-domain, tracing
 │   │   └── src/{lib.rs, place_order.rs}
 │   ├── shop-postgres/            # adapter implementing ports. deps: shop-domain, sqlx
 │   ├── shop-http/                # adapter: axum routes, DTOs, mapping. deps: shop-app, axum
 │   ├── shop-testkit/             # in-memory fakes, fixtures (dev-dependency only)
 │   └── shop-server/  (bin)       # composition root: reads config, wires everything, runs
 └── xtask/ or scripts/            # dev tooling
```

Dependency check (must be acyclic and inward):

```
 shop-server ──► shop-http ──► shop-app ──► shop-domain
      │                            ▲            ▲
      └──────► shop-postgres ──────┴────────────┘
 shop-domain depends on NOTHING internal.
```

### 4.1.4 Trait-based interfaces (ports and adapters)

Define behavior as a trait in the layer that **needs** it; implement it in the layer that **provides** it.

```rust
// shop-domain/src/ports.rs
use crate::{Order, OrderId, RepoError};

pub trait OrderRepository: Send + Sync {
    async fn find(&self, id: OrderId) -> Result<Option<Order>, RepoError>;
    async fn save(&self, order: &Order) -> Result<(), RepoError>;
}

pub trait Clock: Send + Sync { fn now(&self) -> time::OffsetDateTime; }
pub trait PaymentGateway: Send + Sync {
    async fn charge(&self, amount: Money, key: IdempotencyKey) -> Result<ChargeId, PayError>;
}
```

```rust
// shop-app/src/place_order.rs   (generic over ports: static dispatch, testable)
pub struct PlaceOrder<R, P, C> { repo: R, pay: P, clock: C }

impl<R: OrderRepository, P: PaymentGateway, C: Clock> PlaceOrder<R, P, C> {
    pub async fn run(&self, cmd: PlaceOrderCmd) -> Result<OrderId, PlaceOrderError> {
        let order = Order::new(cmd, self.clock.now())?;          // domain validation
        self.pay.charge(order.total(), order.idempotency_key()).await?;
        self.repo.save(&order).await?;
        Ok(order.id())
    }
}
```

```rust
// shop-postgres
pub struct PgOrderRepo { pool: sqlx::PgPool }
impl OrderRepository for PgOrderRepo { /* SQL here */ }

// tests: in-memory fake in shop-testkit
pub struct InMemRepo(Mutex<HashMap<OrderId, Order>>);
impl OrderRepository for InMemRepo { /* ... */ }
```

**Generics vs `dyn` for ports:** generics (as above) = zero-cost, but type parameters spread ("generic infection"). `Arc<dyn OrderRepository>` = simpler signatures, runtime vtable cost (negligible next to a DB call), easier plugin/DI. For I/O-bound ports the vtable cost is irrelevant; pick whichever reads better. (For async traits behind `dyn`, use `#[async_trait]` or return boxed futures.)

Benefits: unit-test use cases with fakes, swap adapters, enforce that business logic never touches SQL.

### 4.1.5 Module design inside a crate

- Group by **feature/domain concept**, not by technical kind (`orders/`, `billing/` vs `models/`, `controllers/`).
- Keep `lib.rs` as a **table of contents**: `mod`s and curated `pub use` re-exports.
- Make items `pub(crate)` by default; promote to `pub` deliberately.
- Avoid deep paths in your public API; re-export (`pub use domain::order::Order;`).
- Prelude module for commonly-used imports in big libraries.
- Avoid circular module dependencies (legal in Rust, but they signal a missing abstraction).

### 4.1.6 API design principles (the Rust API Guidelines, distilled)

1. **Accept general, return specific.** Take `&str`/`&[T]`/`impl AsRef<Path>`/`impl Into<String>`/`impl IntoIterator<Item = T>`; return concrete types or `impl Trait`.
   ```rust
   pub fn open(path: impl AsRef<Path>) -> io::Result<File>;
   pub fn extend_all<I: IntoIterator<Item = u32>>(&mut self, it: I);
   ```
2. **Make borrowing vs ownership explicit and honest.** If you store it, take `T` (owned). If you only read it, take `&T`. Don't take `String` if you don't need ownership.
3. **Use naming conventions:** `as_*` (cheap borrow view), `to_*` (expensive copy), `into_*` (consume), `is_*`/`has_*` (bool), `iter()`/`iter_mut()`/`into_iter()`, `new`/`with_*`/`from_*`/`try_*`, getters without `get_` prefix.
4. **Implement the standard traits** your types should have: `Debug` (almost always), `Clone`, `PartialEq`, `Eq`, `Hash`, `Default`, `Display` (for user-facing), `From`/`TryFrom`, `FromStr`, `Serialize`/`Deserialize` (behind a feature). Missing `Debug` on a public type is a papercut for every user.
5. **Types over booleans & strings** (see §2.3). Avoid `fn f(a: bool, b: bool)`; use enums or builders.
6. **Errors are part of the API:** typed error enums for libraries; `#[non_exhaustive]` so adding variants isn't a breaking change.
7. **Future-proof with `#[non_exhaustive]`** on public structs/enums that may grow. Seal traits you don't want downstream to implement.
8. **Don't leak dependencies in your public API.** If your public signature mentions `tokio::TcpStream` or `serde_json::Value`, that crate's major version bump is now *your* breaking change. Wrap or re-export deliberately.
9. **Document:** `///` docs with `# Examples` (they run as **doctests**), `# Errors`, `# Panics`, `# Safety` (for `unsafe fn`). `#![deny(missing_docs)]` in libraries.
10. **SemVer discipline:** removing/renaming a public item, adding a required trait method, changing a signature, adding a variant to an exhaustive enum, or adding a private field to a struct with public constructor syntax are breaking. Use `cargo-semver-checks` in CI.
11. **Minimize surface area.** Every public item is a promise you must keep.
12. **Make the common case easy, the dangerous case explicit** (`unsafe`, `_unchecked`, `into_raw`).

### 4.1.7 Boundary translation: DTOs vs domain types

```
 HTTP JSON  --(serde)-->  RequestDto  --(TryFrom: validate)-->  DomainCommand
                                                                    |
 HTTP JSON  <--(serde)--  ResponseDto <--(From)------------------  DomainResult
```
Do not let transport/storage formats (`serde` derives, SQL row structs) define your domain types. Convert at the edge. Validation (`TryFrom`) happens exactly once, at the boundary (see "parse, don't validate").

---

## 4.2 Error strategy: `thiserror` for libraries, `anyhow` for applications

### 4.2.1 Two audiences, two needs

| | Library | Application |
|---|---------|-------------|
| Caller wants | to **match** on error kind and react | to **report** the failure and move on |
| Error type | concrete enum/struct, stable, documented | opaque, ergonomic, context-rich |
| Tool | `thiserror` (derive `Error`, `Display`, `From`) | `anyhow::Error` (+ `.context()`) |

### 4.2.2 Library errors with `thiserror`

```rust
use thiserror::Error;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RepoError {
    #[error("record not found: {0}")]
    NotFound(OrderId),

    #[error("version conflict on {id} (expected {expected}, found {found})")]
    Conflict { id: OrderId, expected: u32, found: u32 },

    #[error("database error")]
    Db(#[from] sqlx::Error),          // From impl => `?` converts automatically; #[from] also sets source()
}
```

- `#[error("...")]` generates `Display`.
- `#[from]` generates `From<sqlx::Error>` and wires `source()` (the error chain).
- `#[source]` marks the cause without a `From`.
- Keep the **variants meaningful to callers**. Don't expose a library's private dependency error types directly if you want freedom to change them (wrap in an opaque inner struct if needed).

### 4.2.3 Application errors with `anyhow`

```rust
use anyhow::{Context, Result, bail, ensure};

fn load(path: &Path) -> Result<Config> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("reading config at {}", path.display()))?;
    let cfg: Config = toml::from_str(&text).context("parsing config TOML")?;
    ensure!(cfg.port != 0, "port must be non-zero");
    if cfg.workers == 0 { bail!("workers must be >= 1"); }
    Ok(cfg)
}

fn main() -> Result<()> { run()?; Ok(()) }   // prints error + chain "Caused by:" lines
```

`anyhow::Error` = a boxed `dyn Error + Send + Sync + 'static` with a context chain and optional backtrace. Great at the top of an app. **Don't return `anyhow::Error` from a library's public API**: callers can't match on it (they'd need `downcast_ref`).

### 4.2.4 Error chain visualization

```
 Error: failed to start server
 Caused by:
     0: loading configuration
     1: reading config at /etc/app.toml
     2: No such file or directory (os error 2)
   ^ each .context() wraps the previous error as `source()`
```

### 4.2.5 Mapping errors across layers

```
 domain error (what went wrong in business terms)
      │  mapped at the adapter boundary
      ▼
 HTTP:  NotFound -> 404,  Conflict -> 409,  Validation -> 422,  Db/other -> 500 (log details, hide from client)
```
```rust
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let (status, msg) = match &self {
            ApiError::NotFound => (StatusCode::NOT_FOUND, "not found"),
            ApiError::Invalid(_) => (StatusCode::UNPROCESSABLE_ENTITY, "invalid input"),
            ApiError::Internal(e) => { tracing::error!(error = ?e, "internal error"); (StatusCode::INTERNAL_SERVER_ERROR, "internal error") }
        };
        (status, Json(json!({ "error": msg }))).into_response()
    }
}
```

### 4.2.6 Error-strategy rules

1. Library: typed enum + `thiserror`. App: `anyhow` at the top; typed errors where you need to branch.
2. **Add context at every layer boundary** ("what were we trying to do?"), not just the raw cause.
3. **Log an error once**, at the place that handles it (not at every `?`). Logging-and-returning duplicates noise.
4. **Never leak internals to external clients** (SQL text, file paths, stack traces).
5. Distinguish **retryable vs permanent** errors (see §4.3.2). Encode it in the type (`fn is_retryable(&self) -> bool`).
6. `unwrap`/`expect` only for proven invariants, tests, or `main`-level setup; prefer `expect("why this cannot fail")`.
7. Don't swallow errors (`let _ = result;`, `.ok()`) unless you comment why.

---

## 4.3 Transactions, retries, timeouts, backpressure, logging and tracing, security

These are the "production" concerns. The language doesn't enforce them; **you must design them in.**

### 4.3.1 Transactions

Goal: a group of changes either **all happen or none** (ACID: atomic, consistent, isolated, durable).

```rust
let mut tx = pool.begin().await?;                  // BEGIN
sqlx::query("UPDATE account SET bal = bal - $1 WHERE id = $2").bind(amt).bind(from).execute(&mut *tx).await?;
sqlx::query("UPDATE account SET bal = bal + $1 WHERE id = $2").bind(amt).bind(to).execute(&mut *tx).await?;
tx.commit().await?;                               // COMMIT
// If we return early with `?` (or the future is cancelled), `tx` is DROPPED
// => rollback (sqlx rolls back on drop). RAII gives you safe cleanup.
```

Design points:
- **Keep transactions short.** Don't call external HTTP services or sleep inside one (locks held, connections pinned).
- Transaction boundary belongs in the **application/use-case layer** (a "unit of work"), not scattered in repositories. A common design: repositories take `&mut Transaction` or the use case passes an executor.
- **Isolation level** and **optimistic concurrency** (version column: `UPDATE ... WHERE id=$1 AND version=$2`, check rows affected) to prevent lost updates. The `Conflict` error above supports this.
- **Dual-write problem** (DB + message queue): can't atomically do both. Use the **outbox pattern**: write the event into an `outbox` table in the *same* transaction; a separate relay publishes it (at-least-once). Consumers must be **idempotent**.
- **Sagas** for cross-service workflows: sequence of local transactions with **compensating actions**.
- Remember cancellation (§3.3.4): a dropped future mid-transaction must roll back; don't do irreversible side effects before commit.

```
 Outbox pattern
   BEGIN
     INSERT order ...
     INSERT outbox(event=OrderPlaced, payload)     <- same atomic transaction
   COMMIT
   relay task: SELECT unpublished FROM outbox -> publish -> mark published
   (crash between publish and mark => duplicate publish => consumers dedupe by event id)
```

### 4.3.2 Retries

Retrying makes systems resilient to **transient** failures and **dangerous** otherwise.

Rules:
1. **Retry only retryable errors:** network timeouts, connection resets, 503/429, deadlock/serialization failures. **Never** retry validation errors, 4xx client errors, auth failures.
2. **Only retry idempotent operations**, or make them idempotent with an **idempotency key** sent to the server (so a duplicate charge isn't made).
3. **Exponential backoff with jitter** to avoid synchronized retry storms (thundering herd):
   ```
   delay = min(cap, base * 2^attempt) * random(0.5..1.5)
   ```
4. **Bound it:** max attempts *and* an overall deadline. Respect `Retry-After`.
5. **Retry budget / circuit breaker** so a sick dependency isn't hammered by everyone retrying (retries multiply load: 3 retries across 3 layers = 27x amplification!). Retry at **one layer**, usually the outermost sensible one.
6. Emit metrics/logs for retry counts.

```rust
async fn with_retry<T, E, F, Fut>(mut op: F, max: u32) -> Result<T, E>
where F: FnMut() -> Fut, Fut: Future<Output = Result<T, E>>, E: Retryable {
    let mut attempt = 0;
    loop {
        match op().await {
            Ok(v) => return Ok(v),
            Err(e) if e.is_retryable() && attempt + 1 < max => {
                let backoff = Duration::from_millis(50 * 2u64.pow(attempt)).min(Duration::from_secs(5));
                let jitter = fastrand::f64() * 0.5 + 0.75;
                tokio::time::sleep(backoff.mul_f64(jitter)).await;
                attempt += 1;
            }
            Err(e) => return Err(e),
        }
    }
}
```
(Crates such as `backon`, `tokio-retry`, `tower::retry` provide tested versions. Verify before depending on any, per §6.3.)

```
 Circuit breaker states
   CLOSED ──(failure rate > threshold)──► OPEN  (fail fast, no calls)
     ▲                                      │ after cool-down
     └────(trial calls succeed)──── HALF-OPEN ◄┘
```

### 4.3.3 Timeouts

**Every network call, lock acquisition on external resources, and queue wait needs a timeout.** Without one, a hung dependency hangs your task forever and consumes a connection/permit/slot, which cascades.

```rust
use tokio::time::{timeout, Duration};
let resp = timeout(Duration::from_secs(2), client.get(url).send()).await
    .map_err(|_| MyErr::Timeout)??;     // outer ? = Elapsed, inner ? = request error
```

Design:
- **Layered deadlines:** a request has an overall deadline (e.g., 3s); sub-calls get the *remaining* budget (deadline propagation), never more than the caller allows. Otherwise the client has given up while you keep working.
- Distinguish **connect timeout**, **read/write timeout**, **overall request timeout**, **pool acquire timeout**.
- Remember `timeout` cancels by **dropping** the future (§3.3.4). Ensure that's safe.
- Set DB statement timeouts and server-side limits too.

```
 client (deadline 3s)
   └─► API (budget 3s)
         ├─► service A (≤1s)
         └─► service B (≤1.5s)      sum of sequential budgets ≤ parent budget
```

### 4.3.4 Backpressure

When a producer is faster than a consumer, something must give. **Backpressure** is the mechanism that pushes "slow down" upstream instead of letting queues grow until memory is exhausted.

```
 No backpressure:   fast producer ──► [ UNBOUNDED QUEUE grows... grows... OOM ] ──► slow consumer
 Backpressure:      fast producer ──► [ bounded queue (cap N) ] ──► slow consumer
                         ▲  send().await blocks/awaits when full
                         └──────── producer is slowed (or told to shed load)
```

Tools:
- **Bounded channels** (`mpsc::channel(N)`): the default choice.
- **`Semaphore`** to cap concurrent operations (in-flight requests, DB connections, expensive jobs).
- **`buffer_unordered(N)`** to bound stream concurrency.
- **Connection pools** with max size (and acquire timeout).
- **Load shedding:** when saturated, reject early (HTTP 429/503) instead of queueing forever. `try_send` / `try_acquire` and return "busy". `tower::limit`, `tower::load_shed`.
- **Rate limiting** per client (token bucket, `governor`).
- **Streaming** large bodies instead of buffering them whole; respect TCP flow control (async I/O does this naturally when you `await` writes).
- Choose a **queue policy** deliberately: block, drop newest, drop oldest, or error.

Size queues using Little's Law: `L = λ·W` (items in system = arrival rate × time in system). A queue much larger than you can drain within your latency budget just converts overload into latency.

### 4.3.5 Logging and tracing

**Logs** are discrete events. **Traces** are structured, causally-linked *spans* with timing. In async code, plain logs interleave unreadably across tasks; **spans give context**. The standard stack is the `tracing` crate + `tracing-subscriber` (and OpenTelemetry export via `tracing-opentelemetry`).

```rust
use tracing::{info, warn, error, instrument};

#[instrument(skip(self, cmd), fields(order_id = %cmd.id, user = %cmd.user))]
pub async fn place(&self, cmd: PlaceOrderCmd) -> Result<OrderId, PlaceOrderError> {
    info!("placing order");
    let id = self.repo.save(&order).await.map_err(|e| { error!(error = ?e, "save failed"); e })?;
    Ok(id)
}

// main
tracing_subscriber::fmt()
    .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())   // RUST_LOG=info,my_crate=debug
    .json()                                                               // structured output for log systems
    .init();
```

```
 span: handle_request  (request_id=abc, 120ms)
   ├─ span: authenticate (3ms)
   ├─ span: place_order  (110ms)
   │    ├─ span: db.save (40ms)
   │    └─ span: payment.charge (60ms)   <- retry events attached here
   └─ event: response_sent status=201
 Events are attached to the span they occurred in, even across .await and threads.
```

Best practices:
- **Structured fields** (`user_id = 42`) over formatted strings, so logs are queryable.
- Levels: `error` (needs human action), `warn` (unexpected but handled), `info` (business milestones, low volume), `debug`/`trace` (diagnostics).
- **Correlation/request IDs** propagated through spans (and across services via headers, W3C `traceparent`).
- Use `#[instrument]` with `skip(...)` for large/secret arguments.
- **Never log secrets or PII** (tokens, passwords, full card numbers, personal data). Use wrapper types whose `Debug`/`Display` redact (`secrecy::SecretString`).
- Avoid logging in tight loops; sampling for high-volume traces.
- Pair with **metrics** (counters, histograms: request latency, queue depth, error rate, pool usage) via `metrics`/`prometheus`/OpenTelemetry. The "RED" (Rate, Errors, Duration) and "USE" (Utilization, Saturation, Errors) methods tell you what to measure.
- `tokio-console` for live async task introspection in development.

### 4.3.6 Security

Rust removes **memory-safety** vulnerability classes (buffer overflows, use-after-free, data races) in safe code. Everything else is still on you.

```
 Rust eliminates (safe code):          Rust does NOT eliminate:
  - buffer overflow / OOB               - logic errors, authz bugs
  - use-after-free, double free         - injection (SQL, command, template)
  - data races                          - SSRF, path traversal, XSS (in web output)
  - uninitialized memory reads          - insecure crypto usage, secrets handling
                                        - DoS (algorithmic, unbounded input, resource exhaustion)
                                        - supply-chain compromise (deps, build scripts, proc macros)
                                        - bugs in `unsafe` code and C dependencies
                                        - integer overflow in release (wraps silently by default!)
```

Checklist:

1. **Validate and bound all untrusted input** at the boundary: size limits on bodies/headers/JSON depth, string lengths, collection sizes, timeouts. Parse into validated types (§2.3).
2. **SQL:** use parameterized queries / `sqlx` bind params / query builders. Never `format!` user input into SQL.
3. **Commands & paths:** avoid shelling out; if needed, use `Command::new(prog).arg(x)` (no shell). Canonicalize and confine file paths (prevent `../` traversal; check the resolved path is under the allowed root).
4. **Integer arithmetic:** release builds wrap on overflow by default. Use `checked_*`, `saturating_*`, `wrapping_*` explicitly where it matters (sizes, money, indexes from input), or enable `overflow-checks = true` in the release profile.
5. **Authn/authz:** centralize; deny by default; check authorization on *every* object access (IDOR). Use vetted libraries; don't invent crypto or session schemes.
6. **Crypto:** use well-reviewed crates (`ring`, `rustls`, RustCrypto family, `argon2` for password hashing). Never hand-roll primitives; use constant-time comparison for secrets (`subtle`); use a CSPRNG (`rand::rngs::OsRng`/`getrandom`).
7. **TLS:** `rustls` or native TLS with certificate verification ON; never disable verification "for testing" in shipped code.
8. **Secrets:** from env/secret manager, not source; wrap in `secrecy::Secret<T>` (redacts Debug, zeroizes on drop with `zeroize`); don't log them.
9. **Denial of service:** bound concurrency, request sizes, regex complexity (Rust's `regex` crate is linear-time, avoiding ReDoS; other engines like `fancy-regex` may not), decompression ratios (zip bombs), hash-map keys from attackers (keep SipHash).
10. **Dependencies:** `cargo audit`/`cargo deny` in CI, review new crates, pin via `Cargo.lock`, minimize dependency count, consider `cargo vet`. See §6.3.
11. **`unsafe`:** minimize, isolate, document, test under Miri (§7).
12. **Deserialization:** `serde` is memory-safe, but deserializing untrusted data can still allocate huge amounts or construct invalid logical states; use `#[serde(deny_unknown_fields)]`, size limits, and `TryFrom` validation (`#[serde(try_from = "Raw")]`).
13. **Least privilege & defense in depth:** drop privileges, run as non-root, minimal container images, sandboxing, read-only filesystems.
14. **Panic safety:** an attacker-triggerable panic is a DoS (and a poisoned lock). Handle input errors with `Result`; use catch-all panic handling at task/request boundaries (Tokio isolates panics per task; frameworks often provide a catch-panic layer).
15. **Build reproducibility:** `--locked` builds in CI; verify checksums; treat `build.rs` and proc-macros as code execution at build time.

---

## 4.4 A real reference architecture (ASCII)

Below is a realistic async web service in Rust: HTTP API with Postgres, Redis cache, outbound payment gateway, background worker, and observability. It combines every concept above.

### 4.4.1 System context

```
                              Internet
                                 |
                       +---------v----------+
                       |  Load balancer /   |   TLS termination (or rustls in-process)
                       |  API gateway       |
                       +---------+----------+
                                 |
          +----------------------+-----------------------+
          |                      |                       |
   +------v-------+      +-------v------+        +-------v------+
   | shop-server  |      | shop-server  |  ....  | shop-server  |   stateless replicas
   | (instance 1) |      | (instance 2) |        | (instance N) |
   +--+----+---+--+      +--------------+        +--------------+
      |    |   |
      |    |   +---------------► Payment provider (HTTPS, timeouts, retries, idempotency keys)
      |    +-------------------► Redis (cache / rate-limit counters)
      +------------------------► PostgreSQL (system of record, outbox table)
                                          |
                               +----------v-----------+
                               |  outbox relay worker |──► Message broker (Kafka/NATS/SQS)
                               +----------------------+        |
                                                        +------v-------+
                                                        | consumers     | (idempotent)
                                                        +---------------+
 Telemetry: all instances ──► OpenTelemetry collector ──► traces / metrics / logs backends
```

### 4.4.2 Inside one `shop-server` process

```
+=========================================================================================+
|  shop-server process                       (Tokio multi-thread runtime, N worker threads)|
|                                                                                         |
|  main():  load Config -> init tracing -> build pools -> WIRE dependencies -> serve      |
|           install signal handler (SIGTERM) -> CancellationToken -> graceful shutdown    |
|                                                                                         |
|  +--------------------------- HTTP adapter (axum + tower) ---------------------------+ |
|  |                                                                                     | |
|  |  Incoming TCP ─► hyper ─► tower middleware stack (outermost first):                 | |
|  |    [TraceLayer: request span + request_id]                                          | |
|  |    [CatchPanicLayer]                                                                | |
|  |    [TimeoutLayer: overall deadline]                                                 | |
|  |    [ConcurrencyLimit / LoadShed: backpressure, shed with 503]                       | |
|  |    [RateLimit per client]                                                           | |
|  |    [Body size limit]                                                                | |
|  |    [AuthN: verify token -> Principal]                                               | |
|  |        │                                                                            | |
|  |        ▼                                                                            | |
|  |    Router ─► handler fn ─► Extractors parse JSON into RequestDto                    | |
|  |                 │             (serde, deny_unknown_fields)                          | |
|  |                 ▼                                                                   | |
|  |           TryFrom<RequestDto> for Command   ◄── validation, "parse don't validate"  | |
|  +-----------------┼-------------------------------------------------------------------+ |
|                    ▼                                                                      |
|  +---------------------- Application layer (shop-app) ------------------------------+   |
|  |  PlaceOrder<R,P,C>::run(cmd)    (use case; owns the transaction boundary)         |   |
|  |    1. domain: Order::new(cmd, clock.now())      -> pure, returns Result<_, DomErr>|   |
|  |    2. authz check (Principal can act on this resource?)                           |   |
|  |    3. begin tx                                                                    |   |
|  |    4. repo.save(order) + outbox.insert(event)       (atomic)                      |   |
|  |    5. commit                                                                      |   |
|  |    6. payment.charge(..., idempotency_key)  (timeout + retry on transient only)   |   |
|  +-------+------------------------+-------------------------+------------------------+   |
|          │ uses PORT traits       │                         │                            |
|          ▼                        ▼                         ▼                            |
|  +---------------+     +---------------------+    +----------------------+              |
|  | OrderRepo     |     | PaymentGateway      |    | Cache                |   ports =     |
|  | (trait)       |     | (trait)             |    | (trait)              |   traits in   |
|  +-------+-------+     +----------+----------+    +----------+-----------+   domain/app  |
|          │ implemented by         │                          │                           |
|  +-------v--------+   +-----------v-----------+   +----------v-----------+  adapters    |
|  | PgOrderRepo    |   | HttpPaymentGateway    |   | RedisCache           |  (infra)     |
|  | sqlx::PgPool   |   | reqwest + retry+CB    |   | redis ConnectionMgr  |              |
|  | (max conns)    |   | (timeouts, budget)    |   |                      |              |
|  +----------------+   +-----------------------+   +----------------------+              |
|                                                                                          |
|  +----------------------------- Domain (shop-domain) ------------------------------+    |
|  |  Order, OrderId(newtype), Money(newtype), Email(validated), OrderState enum     |    |
|  |  invariants enforced in constructors; typestate for lifecycle where valuable    |    |
|  |  NO I/O, NO async, NO framework types                                           |    |
|  +---------------------------------------------------------------------------------+    |
|                                                                                          |
|  Background tasks (spawned, tracked in JoinSet, stop on CancellationToken):            |
|    - outbox relay loop     - cache refresher      - metrics exporter                    |
+==========================================================================================+
```

### 4.4.3 Request lifecycle (sequence)

```
 Client        Gateway      axum+tower        UseCase        Postgres      Payment
   |  POST /orders |            |               |              |             |
   |-------------->|----------->|               |              |             |
   |               |   [trace span begins, request_id, deadline=3s]           |
   |               |            |--auth,limits->|              |             |
   |               |            |  parse+validate DTO->Command |             |
   |               |            |-------------->| Order::new() (pure)         |
   |               |            |               |--BEGIN------>|             |
   |               |            |               |--INSERT order+outbox------>|
   |               |            |               |--COMMIT----->|             |
   |               |            |               |--charge(idem key, timeout)->|
   |               |            |               |<-----------------Ok/Err-----|
   |               |            |<--Result------|              |             |
   |               |            | map domain error -> HTTP status             |
   |<--201 / 4xx / 5xx----------|  [span ends: status, latency recorded]      |
```
Questions this diagram forces you to answer (an architecture review checklist): What if the process crashes after COMMIT but before `charge`? (Recovery job / state machine with `PendingPayment`.) What if the client disconnects mid-request and the future is dropped? (Spawn the critical section as its own task.) What if `charge` times out but actually succeeded? (Idempotency key + reconciliation.)

### 4.4.4 Concurrency and resource map

```
 Resource            Bound                         Failure behavior
 ------------------  ----------------------------  ---------------------------------
 In-flight requests  ConcurrencyLimit(512)         excess => 503 fast (load shed)
 DB connections      pool max=20, acquire timeout  waits <= 500ms, then error => 503
 Outbound payment    Semaphore(50) + timeout 2s    circuit breaker opens when failing
 Outbox relay queue  bounded channel(1000)         relay slows; DB buffers (durable)
 Worker threads      = CPU cores                   never block: spawn_blocking for CPU
 Memory per request  body limit 1 MiB              413 Payload Too Large
```

### 4.4.5 Graceful shutdown flow

```
 SIGTERM
   │
   ▼
 CancellationToken.cancel()
   ├─► HTTP server stops accepting new connections (graceful_shutdown)
   ├─► in-flight requests finish (bounded by overall shutdown timeout, e.g. 30s)
   ├─► background workers see token, finish current item, exit
   ├─► JoinSet.join_all() with timeout
   ├─► flush tracing/metrics exporters
   └─► close pools; exit(0)   (if timeout exceeded: log + exit(1))
```

---

# 5. DSA and Performance

## 5.1 Time and space complexity, choosing the right data structure

### 5.1.1 Big-O in practice

Big-O describes how cost **grows with input size n**, ignoring constants. Constants and memory behavior still dominate for small n and sometimes for large n.

```
 n=1,000,000         ops (approx)
 O(1)                1
 O(log n)            20
 O(n)                1,000,000
 O(n log n)          20,000,000
 O(n^2)              1,000,000,000,000   <- hours; the classic "accidentally quadratic"
 O(2^n)              impossible
```

Be precise about **which** n and **which** case (worst, average, amortized):
- **Amortized O(1)** for `Vec::push`: occasional O(n) reallocation averaged over many pushes.
- **Average vs worst:** `HashMap` is average O(1); worst case degrades with many collisions (hence SipHash randomization vs adversarial keys).
- **Space complexity:** extra memory beyond the input. Iterators are O(1) extra; `collect()` into a `Vec` is O(n).

### 5.1.2 Complexity cheat sheet for std

| Structure | Index | Push back | Push front | Insert middle | Search | Notes |
|-----------|-------|-----------|------------|---------------|--------|-------|
| `Vec<T>` | O(1) | O(1)* | O(n) | O(n) | O(n) / O(log n) if sorted (`binary_search`) | contiguous; `*` amortized |
| `VecDeque<T>` | O(1) | O(1)* | O(1)* | O(n) | O(n) | ring buffer |
| `LinkedList<T>` | O(n) | O(1) | O(1) | O(1) with cursor | O(n) | cache-hostile; rarely right |
| `HashMap/HashSet` | n/a | O(1) avg | n/a | n/a | O(1) avg | unordered |
| `BTreeMap/BTreeSet` | n/a | O(log n) | n/a | O(log n) | O(log n) | ordered, range queries |
| `BinaryHeap` | peek O(1) | push O(log n) | n/a | n/a | O(n) | pop-max O(log n) |
| `String` | by byte range | O(1)* push | O(n) | O(n) | O(n·m) naive | UTF-8 |

Sorting: `sort` (stable, O(n log n), uses extra memory), `sort_unstable` (typically faster, O(n log n), in place), `select_nth_unstable` (O(n) partial selection / median), `binary_search` (O(log n), needs sorted input).

### 5.1.3 Choosing the right structure: decision flow

```
 What do you do most?
  │
  ├─ iterate everything, append at the end ───────────────► Vec<T>
  ├─ FIFO queue / sliding window ─────────────────────────► VecDeque<T>
  ├─ lookup by key, order irrelevant ─────────────────────► HashMap / HashSet
  ├─ lookup by key AND need sorted order / ranges / min-max key ─► BTreeMap / BTreeSet
  ├─ repeatedly take the largest/smallest (scheduler, top-k, Dijkstra) ─► BinaryHeap
  ├─ small number of items (<~16-32) ─────────────────────► just a Vec + linear scan (beats HashMap!)
  ├─ keys are small dense integers ───────────────────────► Vec<Option<T>> / slab / index-as-key
  ├─ bitsets of flags ────────────────────────────────────► bitvec / fixedbitset / u64 bit tricks
  ├─ string prefix queries ───────────────────────────────► trie / fst crate / sorted Vec + binary search
  ├─ graph ───────────────────────────────────────────────► adjacency list Vec<Vec<usize>> (or petgraph)
  └─ many inserts/removes of stable handles ──────────────► slab / generational arena (slotmap)
```

### 5.1.4 Hardware reality: cache, locality, branch prediction

Modern CPUs are **memory-bound**: a cache miss to RAM costs ~100x a L1 hit.

```
 Latency (rough orders of magnitude)
 L1 cache     ~1 ns        (a few cycles)
 L2 cache     ~3-5 ns
 L3 cache     ~10-20 ns
 RAM          ~60-100 ns
 SSD read     ~100 microseconds
 Network RTT (same DC) ~500 microseconds
```

Consequences:
- **Contiguous > pointer-chasing.** `Vec<T>` iteration is sequential and prefetch-friendly. `LinkedList`, `Vec<Box<T>>`, and `HashMap` of boxed values chase pointers => cache misses. This is why a linear scan of a small `Vec` can beat a `HashMap` lookup.
- **Array-of-Structs vs Struct-of-Arrays (SoA):** if a hot loop touches only one field, storing fields in separate `Vec`s keeps data dense.
  ```
  AoS: [x y z id name][x y z id name]...   loop over x loads unneeded bytes
  SoA: xs:[x x x x ...] ys:[y y y ...]     loop over xs streams only xs
  ```
- **Struct size** matters: smaller structs => more per cache line (64 bytes). Reorder fields, shrink integer types, box rarely used large fields.
- **False sharing:** independent data on one cache line modified by different threads ping-pongs the line; pad hot per-thread data.
- **Branch misprediction:** unpredictable branches in hot loops hurt; sorting data first, or branchless formulations, can help.
- **Allocation** is a hidden cost center: reduce count, not just size.

### 5.1.5 Algorithms you should recognize

- **Searching/sorting:** binary search, merge/quick/heap sort, top-k with a heap (O(n log k)), selection (quickselect).
- **Two pointers / sliding window** over slices and `windows()`.
- **Hashing:** dedupe, grouping, frequency counting, two-sum.
- **Prefix sums / difference arrays** for range queries.
- **Graph:** BFS (shortest path unweighted), DFS, Dijkstra (`BinaryHeap<Reverse<_>>`), topological sort, union-find (disjoint set).
- **Dynamic programming:** memoization (`HashMap`) vs tabulation (`Vec`), exploit that tables are often contiguous.
- **Greedy, divide-and-conquer, backtracking** at the concept level.
- **Probabilistic structures:** Bloom filter (membership with false positives), HyperLogLog (cardinality), count-min sketch.
- **String algorithms:** KMP/Aho-Corasick (`aho-corasick` crate), tries, suffix arrays.

Rust-specific patterns:
- Graph/tree algorithms use **indices instead of references** to dodge borrow-checker pain and improve locality.
- Dijkstra: `BinaryHeap` is a max-heap, so push `Reverse((dist, node))`.
- `f64` isn't `Ord`; use `ordered-float` or `total_cmp`.
- Avoid O(n^2) hidden in loops: `vec.contains(&x)` inside a loop, `remove(0)` in a loop, `string + &string` repeated, `insert(0, ..)`, repeated `.clone()` of big structures, `s.chars().nth(i)` in a loop (O(n) each).

### 5.1.6 A mental checklist before optimizing

1. What is **n**, realistically, now and in a year?
2. What is the **dominant operation**? (reads vs writes, point lookup vs scan)
3. Is the problem **CPU, memory/cache, allocation, I/O, lock contention, or algorithmic**? They have different cures.
4. Is the structure **contiguous**? Can I avoid allocations in the hot loop?
5. **Measure** before deciding (next section).

---

## 5.2 Profiling and benchmarking

> **Rule 0:** Never optimize without measuring. Intuition about performance is wrong often enough that guessing is a form of gambling.

### 5.2.1 Benchmark vs profile

| | Benchmark | Profile |
|---|-----------|---------|
| Question | "How fast is X? Did my change help?" | "Where is the time/memory going?" |
| Scope | small, controlled, repeatable | whole program under realistic load |
| Tools | `criterion`, `divan`, `cargo bench`, `hyperfine` | `perf`, `flamegraph`, `samply`, `valgrind/callgrind`, `heaptrack`, `dhat`, `tokio-console` |

### 5.2.2 Release mode matters

Debug builds can be 10-100x slower. **Always benchmark `--release`** with realistic settings. For profiling, keep symbols: in `Cargo.toml`, `[profile.release] debug = 1` (or `"line-tables-only"`). Consider `lto`, `codegen-units = 1`, `target-cpu=native` (only for local experiments) when chasing the last percent.

### 5.2.3 Microbenchmarks with Criterion

```rust
// benches/parse.rs
use criterion::{black_box, criterion_group, criterion_main, Criterion};

fn bench(c: &mut Criterion) {
    let input = std::fs::read_to_string("fixtures/big.txt").unwrap();
    c.bench_function("parse_big", |b| b.iter(|| parse(black_box(&input))));
}
criterion_group!(benches, bench);
criterion_main!(benches);
```
- `black_box` prevents the optimizer from deleting work whose result is unused.
- Criterion runs many iterations, reports mean, confidence intervals, and detects regression vs a saved baseline.
- Pitfalls: benchmarking with unrealistic data sizes, cold vs warm cache, measuring setup in the loop (use `iter_batched`), noisy machine (close other apps; pin CPU; fixed frequency), dead-code elimination, comparing across different machines.
- Use **representative inputs** (sizes and distributions from production).

### 5.2.4 Profiling workflow

```
 1. Define a goal & metric (p99 latency < 50ms, throughput > 10k rps, RSS < 500MB)
 2. Reproduce with a realistic load (load test: wrk, k6, oha, criterion with real data)
 3. Profile:
      CPU:      cargo flamegraph / perf record -g / samply
      Memory:   dhat-rs, heaptrack, valgrind massif, jemalloc profiling
      Async:    tokio-console, tracing spans with timing
      Locks:    perf, off-CPU profiles, parking_lot deadlock detection / contention counters
 4. Read the flamegraph: wide boxes at the TOP = where time is actually spent
 5. Form a hypothesis about ONE bottleneck; change ONE thing
 6. Re-measure. Keep only changes that measurably help.
 7. Stop when the goal is met (diminishing returns).
```

Flamegraph anatomy:

```
 |<------------------------- main (100%) ------------------------->|
 |<---------- handle_request (80%) ---------->|<-- other (20%) --->|
 |<-- parse_json (50%) -->|<- db (20%) ->|...  |
 |<-- serde_json::from_str (45%)  ----->|
      ^ width = share of samples; height = call depth.
        Optimize the WIDEST plateau first (Amdahl's law).
```

**Amdahl's law:** speeding up a part that takes fraction `p` of runtime by factor `s` yields overall speedup `1 / ((1-p) + p/s)`. Optimizing a 5% section can never give more than a 5% gain.

### 5.2.5 Common Rust performance wins (after measuring!)

| Finding | Typical fix |
|---------|-------------|
| Time in `malloc/free` | reuse buffers, `with_capacity`, `smallvec`, arena, avoid `clone`/`to_string`, `Cow`, faster allocator |
| Time in hashing | faster hasher (`ahash`, `fxhash`) for trusted keys; better key type |
| Time in `memcpy` | avoid moving big structs (`Box` them / pass `&`), avoid unnecessary clones |
| Bounds checks in hot loop | iterators, `chunks_exact`, slice patterns, hoisting length (verify with benchmark), rarely `get_unchecked` (unsafe) |
| Cache misses | contiguous layouts, SoA, smaller structs, indices not pointers, sort for locality |
| Lock contention | shorten critical sections, shard, `RwLock`/lock-free reads (`arc-swap`), message passing |
| Serialization cost | zero-copy formats/parsers, avoid intermediate `Value` trees, borrowed deserialization, binary formats |
| Async latency | find blocking calls, bound concurrency, avoid holding locks across await, batch I/O |
| Many small syscalls | buffer (`BufReader`/`BufWriter`), batch writes, vectored I/O |
| Debug-formatting/logging in hot path | level checks, lazy fields, sampling |
| Compile-time inflation | fewer generic instantiations, `dyn` at boundaries, `cargo bloat`, `cargo llvm-lines` |

### 5.2.6 Parallelism and SIMD (awareness)

- Data parallelism: `rayon` (`par_iter`); beware tiny work items (overhead dominates) and false sharing.
- SIMD: compilers auto-vectorize simple iterator loops in release mode; explicit via `std::simd` (nightly/portable), `wide`, or `std::arch` intrinsics (unsafe).
- Understand **Amdahl's law** and **Gustafson's law**; more threads don't help serial or memory-bound sections.

### 5.2.7 Performance regression prevention

- Benchmarks in CI (noisy; use relative comparison with thresholds, or dedicated hardware).
- Track production metrics (latency histograms p50/p95/p99, throughput, allocations, RSS).
- Write down performance budgets ("parsing 1MB must take < 5ms") and test them.

---

# 6. Verification

> Compiling is the *start* of correctness, not the end. The type system proves memory safety and data-race freedom in safe code. It does **not** prove your logic, your protocol, your performance, or that a suggested crate is real.

## 6.1 Unit, integration and property tests, fuzzing

### 6.1.1 The testing pyramid and what each layer catches

```
                    /\
                   /  \        End-to-end / system tests (few, slow, brittle, high realism)
                  /----\
                 /      \      Integration tests (some): real DB/HTTP, public API only
                /--------\
               /          \    Unit tests (many, fast): one function/type, in isolation
              /------------\
             / property tests\  Generate hundreds of inputs; check invariants
            /  fuzzing       \  Mutate inputs automatically to find crashes in parsers
           /------------------\
         static: types, clippy, rustfmt, audit, miri   (cheapest, run always)
```

### 6.1.2 Unit tests

Live next to the code in a `#[cfg(test)]` module; can test **private** functions.

```rust
pub fn parse_port(s: &str) -> Result<u16, PortError> { /* ... */ }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_port() { assert_eq!(parse_port("8080").unwrap(), 8080); }

    #[test]
    fn rejects_zero() { assert!(matches!(parse_port("0"), Err(PortError::OutOfRange))); }

    #[test]
    #[should_panic(expected = "overflow")]
    fn panics_on_overflow() { /* ... */ }

    #[test]
    fn returns_result() -> Result<(), Box<dyn std::error::Error>> { parse_port("1")?; Ok(()) }
}
```
Tools: `assert!`, `assert_eq!`, `assert_ne!`, `debug_assert!`, `matches!`. Snapshot testing: `insta`. Better diffs: `pretty_assertions`. Parametrized tests: `rstest`/`test-case`.

What to test: happy path, boundaries (0, 1, max, max+1, empty), error paths, each enum variant, **invariants after each mutation**, and a regression test for every bug found.

### 6.1.3 Doc tests

Code blocks in `///` comments compile and run under `cargo test`. They keep documentation honest and double as usage examples.

```rust
/// Adds two numbers.
/// ```
/// assert_eq!(my_crate::add(2, 2), 4);
/// ```
pub fn add(a: i32, b: i32) -> i32 { a + b }
```

### 6.1.4 Integration tests

Files in `tests/`. Each is compiled as a **separate crate** that can use only your **public API** (like a real user).

```
 my_crate/
 ├── src/lib.rs
 └── tests/
     ├── common/mod.rs      # shared helpers (not treated as a test file)
     └── api_flow.rs        # use my_crate::*; exercises public surface
```

For services: spin up real dependencies (Postgres via `testcontainers`, `sqlx::test` which gives each test an isolated database), use in-memory fakes of ports for fast tests, and `wiremock`/`httpmock` for external HTTP. Test the HTTP layer with the router directly (`tower::ServiceExt::oneshot`) without opening sockets.

Async tests: `#[tokio::test]`; use `tokio::time::pause()` (with the `test-util` feature) to control time deterministically instead of real sleeps.

Test design tips:
- **Fakes over mocks** when possible (in-memory repo) because they test behavior rather than call sequences. Use `mockall` when interaction verification is the point.
- Inject **clocks** and **ID/random generators** as traits so tests are deterministic.
- Make tests **independent and order-insensitive** (they run in parallel by default).
- No flaky sleeps: wait on conditions/events.

### 6.1.5 Property-based testing

Instead of hand-picking examples, state a **property** (an invariant that holds for *all* inputs); the framework generates many random inputs and **shrinks** failures to a minimal counterexample.

```rust
use proptest::prelude::*;

proptest! {
    // round-trip property
    #[test]
    fn encode_decode_roundtrip(v in any::<Vec<u8>>()) {
        prop_assert_eq!(decode(&encode(&v)).unwrap(), v);
    }

    // oracle property: optimized version agrees with a simple reference version
    #[test]
    fn fast_sort_matches_std(mut v in prop::collection::vec(any::<i32>(), 0..1000)) {
        let mut expected = v.clone(); expected.sort();
        fast_sort(&mut v);
        prop_assert_eq!(v, expected);
    }
}
```

Property families to look for:

| Property | Example |
|----------|---------|
| **Round trip** | `parse(print(x)) == x`, `decode(encode(x)) == x` |
| **Idempotence** | `normalize(normalize(x)) == normalize(x)` |
| **Invariant preservation** | after any sequence of operations, `is_valid(state)` |
| **Oracle / model** | complex implementation vs naive obviously-correct one |
| **Commutativity / associativity** | merge operations, CRDTs |
| **Monotonicity / bounds** | output within range, sorted, length preserved |
| **No panic** | arbitrary input never panics (returns `Err`) |

**Stateful/model-based testing:** generate random *sequences of operations*, apply to both your system and a simple model (e.g., `HashMap`), and compare after each step. Excellent for caches, queues, state machines, and storage engines. Crates: `proptest`, `quickcheck`, `proptest-state-machine`, `arbitrary`.

### 6.1.6 Fuzzing

Fuzzing feeds **coverage-guided mutated** inputs to a target to find crashes, panics, hangs, and (with sanitizers/Miri) memory errors. Best for **parsers, decoders, protocol handlers, anything consuming untrusted bytes**.

```
 corpus (seed inputs) ──► mutate ──► run target ──► new coverage? ──yes──► add to corpus
                                         │
                                         └─ crash / panic / timeout ──► save reproducer
```

```rust
// fuzz/fuzz_targets/parse.rs   (cargo install cargo-fuzz; cargo fuzz init; cargo fuzz run parse)
#![no_main]
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let _ = my_crate::parse(data);     // must never panic / hang / UB
});
```
- Structure-aware fuzzing via the `arbitrary` crate: derive `Arbitrary` to generate valid-ish structured inputs.
- Tools: `cargo-fuzz` (libFuzzer), `afl.rs`, `honggfuzz`. Run fuzzers in CI for a time budget and keep a corpus; run under sanitizers for `unsafe`/FFI code.
- Fuzzing finds **"it must not crash"** bugs. Combine with assertions (round-trip checks inside the target) to find logic bugs too.

### 6.1.7 Concurrency testing

- `loom`: exhaustively explores thread interleavings of small concurrent code (under its model of atomics/mutex). Finds races in lock-free/`unsafe` primitives.
- Stress tests with many threads/tasks; run repeatedly; `cargo nextest` with retries to detect flakiness (don't just hide it).
- ThreadSanitizer (nightly) for data race detection.
- `shuttle` for randomized scheduling tests of async/sync code.

### 6.1.8 Coverage and mutation testing

- `cargo llvm-cov` / `tarpaulin`: which lines ran. Coverage tells you what is **untested**, not what is **well tested**.
- `cargo mutants`: mutate your code (flip `<` to `<=`, delete statements) and check tests fail. Surviving mutants reveal weak assertions.

### 6.1.9 Test strategy checklist

- [ ] Every public function has happy path + at least one error case
- [ ] Boundaries and empty/huge inputs covered
- [ ] Round-trip/oracle properties for parsers and data structures
- [ ] Fuzz target for every untrusted-input parser
- [ ] Time, randomness, IDs injected, not hard-coded
- [ ] Integration test for each external boundary (DB, HTTP)
- [ ] Concurrency-sensitive code has a loom/stress test
- [ ] Failure injection: what if the dependency times out, returns garbage, or closes mid-stream?

---

## 6.2 `clippy`, `rustfmt`, `cargo audit`, Miri

### 6.2.1 The verification toolchain at a glance

```
 write code
    │
    ▼
 cargo fmt --check      style: consistent formatting (rustfmt)
 cargo clippy           lints: 700+ checks for bugs, perf, style, complexity
 cargo check / build    types + borrow checker
 cargo test             unit + integration + doc tests
 cargo miri test        undefined behavior detection (for unsafe code)
 cargo audit / deny     known vulnerabilities, licenses, banned/duplicate crates
 cargo semver-checks    accidental public API breakage (libraries)
 cargo udeps / machete  unused dependencies
    │
    ▼
 CI gate  ──► merge
```

### 6.2.2 `rustfmt`

Automatic, opinionated formatting. Ends style debates and shrinks diffs.

```
 cargo fmt              # format
 cargo fmt --all -- --check   # CI: fail if not formatted
 rustfmt.toml           # optional config (max_width, imports_granularity, ...)
```

### 6.2.3 `clippy`

The official linter. Lint groups:

| Group | Meaning | Default |
|-------|---------|---------|
| `clippy::correctness` | likely bugs | deny (error) |
| `clippy::suspicious` | probably wrong | warn |
| `clippy::style` | idiomatic code | warn |
| `clippy::complexity` | simplifiable code | warn |
| `clippy::perf` | performance | warn |
| `clippy::pedantic` | stricter, opinionated | allow (opt in) |
| `clippy::restriction` | restrict language features (e.g. `unwrap_used`) | allow (opt-in selectively) |
| `clippy::nursery` | new/unstable lints | allow |

```
 cargo clippy --all-targets --all-features -- -D warnings      # CI gate
```

Useful opt-ins for production code:
```rust
#![deny(unsafe_op_in_unsafe_fn)]
#![warn(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::dbg_macro, clippy::todo)]
#![warn(clippy::await_holding_lock, clippy::await_holding_refcell_ref)]   // already helpful defaults
```
Lints worth understanding: `needless_clone`/`redundant_clone`, `large_enum_variant`, `needless_collect`, `manual_*` (use std helpers), `await_holding_lock`, `let_underscore_future`, `unused_async`, `cast_possible_truncation` (pedantic), `indexing_slicing` (restriction).

**Never blanket-`#[allow]` lints to silence them.** If you allow one, scope it narrowly and explain why in a comment (`#[allow(clippy::too_many_arguments, reason = "...")]`).

### 6.2.4 `cargo audit` and `cargo deny`

- `cargo audit` checks `Cargo.lock` against the **RustSec Advisory Database**: known vulnerabilities, unsound crates, unmaintained crates, yanked versions.
- `cargo deny` goes further with a policy file (`deny.toml`): advisories, **licenses** allowed, **banned** crates, **duplicate versions**, allowed registries/git sources.
- `cargo vet` (supply chain audits: track which crates a trusted party has reviewed) and `cargo crev` (community code reviews).

Run in CI on a schedule too, because new advisories appear for code that hasn't changed. Treat "unmaintained" and "unsound" warnings as signals to evaluate replacements.

### 6.2.5 Miri

Miri is an **interpreter for Rust's mid-level IR** that executes your code (tests) while checking for **undefined behavior** that the compiler can't catch in `unsafe` code.

```
 rustup +nightly component add miri
 cargo +nightly miri test            # run your tests under Miri
 MIRIFLAGS="-Zmiri-many-seeds" cargo +nightly miri test   # explore different thread schedules
```

It detects, among other things:
- out-of-bounds and use-after-free memory accesses
- reads of uninitialized memory
- invalid values (e.g., a `bool` that isn't 0/1, null `&T`, dangling references)
- misaligned pointer access
- violations of **aliasing rules** (Stacked Borrows / Tree Borrows models): e.g., creating `&mut` while another pointer is still used
- data races (in its model) and some memory leaks
- incorrect `Layout` use, invalid `transmute`

Limits:
- Only checks paths your **tests actually execute** (so test coverage of the unsafe code matters).
- Much slower than native (10-100x); skip heavy tests under Miri with `#[cfg_attr(miri, ignore)]`.
- Limited support for FFI/C code and some OS APIs (it can't run arbitrary foreign functions).
- Passing Miri is strong evidence, not proof.

Related tools: AddressSanitizer/ThreadSanitizer/MemorySanitizer (nightly `-Zsanitizer=`), `valgrind`, `cargo careful` (extra debug assertions in std), `loom`, and formal verification (Kani, Prusti, Creusot, Verus) for critical invariants.

---

## 6.3 Checking that every crate the AI suggests exists and is trustworthy

> **Why this section exists:** language models (including me) can **hallucinate** crate names, versions, feature flags, and function signatures. Attackers exploit this with **"slopsquatting"**/typosquatting: they register the plausible-sounding names that AIs invent and publish malicious code under them. Adding an unverified dependency means running someone else's code with your privileges at **build time** (`build.rs`, proc-macros) and **runtime**.

### 6.3.1 Failure modes with AI-suggested Rust code

| Failure | Example | Effect |
|---------|---------|--------|
| **Nonexistent crate** | `use fast_json_ultra::parse;` | Build fails (best case) or someone registered it maliciously (worst case) |
| **Real crate, wrong API** | method names from an older/newer version | compile errors, or silently different semantics |
| **Wrong version/feature flags** | `tokio = "0.2"` with 1.x examples; missing `features = ["macros"]` | confusing errors |
| **Abandoned/unmaintained crate** | last release years ago, open advisories | unpatched vulns |
| **Typosquat of a popular crate** | `serd`, `tokio-utils` (instead of `tokio-util`), `reqwests` | malicious code |
| **Plausible but unnecessary dep** | pulling a crate for 3 lines of code | bigger attack surface |
| **Outdated patterns** | `try!` macro, old `async-std` idioms, deprecated APIs | tech debt |
| **Unsafe/`unsafe` suggestions** | "just use `unsafe` here for speed" | UB, security bugs |

### 6.3.2 Verification procedure (do this for every new dependency)

```
 AI suggests crate `foo`
        │
        ▼
 1. EXISTS?       Search crates.io (or `cargo search foo`, `cargo info foo`).
        │          Exact spelling. No result => reject.
        ▼
 2. RIGHT ONE?    Same name as intended? Compare with the well-known crate in that area.
        │          Beware near-duplicates (`serde_json` vs `serde-json`, `log` vs `logs`).
        ▼
 3. LEGITIMATE?   Check on crates.io / lib.rs / docs.rs:
        │            - Downloads (total & recent) relative to its niche
        │            - Age & release history (steady vs brand new / single burst)
        │            - Owners/publishers (known org? multiple maintainers?)
        │            - Repository link present and the repo matches the crate (not empty/forked clone)
        │            - Source in repo actually matches published package (cargo-vet/crev, `cargo package` diff)
        │            - README/docs quality, examples, tests, CI
        ▼
 4. MAINTAINED?   Last commit/release date, open issues/PR response, MSRV policy,
        │          RustSec advisories (cargo audit), "unmaintained" flags.
        ▼
 5. SAFE?         - License compatible (cargo deny)
        │          - Does it have build.rs or proc-macros? (runs code at build time; skim them)
        │          - Count `unsafe` (cargo geiger); is it justified?
        │          - Transitive dependency count (cargo tree); heavy trees = bigger risk
        │          - Network/filesystem/process access it shouldn't need?
        ▼
 6. NEEDED?       Could std or an already-used crate do this in a few lines? Prefer fewer deps.
        │
        ▼
 7. PIN & GATE:   Commit Cargo.lock; build with --locked in CI;
                  run cargo audit + cargo deny; review the dependency diff in PRs.
```

Concrete commands:

```
 cargo search tokio-util --limit 5     # does it exist? what are close names?
 cargo info tokio-util                 # metadata (newer cargo)
 cargo add serde --features derive     # resolves the real latest version; fails on nonexistent crates
 cargo tree -d                         # duplicate versions
 cargo tree -i suspicious_crate        # who pulls it in?
 cargo audit                           # advisories
 cargo deny check                      # licenses / bans / sources
 cargo geiger                          # unsafe usage across the tree
 cargo vet                             # supply-chain audit status
 cargo update -p foo --dry-run         # preview changes
```
Open `docs.rs/<crate>` and read the **actual** API for the **actual** version in your `Cargo.lock`; don't trust remembered signatures, including mine.

### 6.3.3 Verifying the code, not just the dependency

1. **Compile it.** Hallucinated functions/traits fail fast.
2. **Read every `unsafe` block** and every `use` of an unfamiliar crate.
3. **Write tests first or alongside**: AI code that "looks right" often handles only the happy path.
4. Check **edge cases** the AI skipped: empty input, overflow, Unicode, cancellation, error propagation, blocking in async.
5. **Run clippy, tests, Miri (if `unsafe`)**, and `cargo audit`.
6. Be suspicious of: unnecessary `.clone()`/`Arc<Mutex<_>>` everywhere, `unwrap()` on input-dependent results, holding locks across `.await`, `std::thread::sleep` in async, unbounded channels, `unsafe` for speed with no benchmark, `#[allow(...)]` sprinkled to silence the compiler, `panic = abort` and `lto` flags copy-pasted without understanding.
7. Ask the AI **why**, and ask for the **alternative** (std-only solution). Then verify its claims against official docs. Treat AI output as an *untrusted pull request from a fast, confident junior*: useful, needs review.
8. For *Rust language features and API names*, check the official docs (doc.rust-lang.org, docs.rs, the Rust Reference, the std docs). Version-specific features (e.g., `async fn` in traits, `let-else`, edition changes) need the right toolchain; check `rustc --version`.

### 6.3.4 Policy for teams

- Maintain an **allowlist** of approved crates; new additions go through review.
- Use a **private registry/mirror** or `cargo vendor` for controlled builds.
- Restrict CI network access; use `--locked`/`--frozen`/`--offline` where feasible.
- Enable **2FA and trusted publishing** if you publish crates.
- Dependabot/Renovate for updates **with review**, not blind auto-merge.

---

# 7. `unsafe` and FFI

## 7.1 What `unsafe` actually is

`unsafe` does **not** turn off the borrow checker or type checker. It unlocks exactly **five superpowers** that the compiler cannot verify:

1. Dereference a **raw pointer** (`*const T`, `*mut T`)
2. Call an **`unsafe` function** (including FFI functions)
3. Access or modify a **mutable `static`**
4. Implement an **`unsafe` trait** (`Send`, `Sync`, `GlobalAlloc`...)
5. Access fields of a **`union`**

(plus `unsafe extern` blocks and some attribute forms in newer editions.)

```
 +--------------------------------------------------------------+
 |  safe Rust:    compiler PROVES absence of UB                  |
 |  unsafe Rust:  YOU promise absence of UB; compiler trusts you |
 |                                                               |
 |  `unsafe` = "I have checked the invariants the compiler can't"|
 +--------------------------------------------------------------+
```

### 7.1.1 Undefined Behavior (UB)

UB means the program has no defined meaning; the optimizer is allowed to assume it never happens, so symptoms can be **anything**, including "works in debug, breaks in release", "works until the compiler is upgraded", or exploitable vulnerabilities. Examples of UB in Rust:

- Dereferencing a null, dangling, or misaligned pointer
- Out-of-bounds memory access
- Data races
- Violating aliasing rules: two live `&mut` to the same data, or `&mut` while a `&` is used afterward
- Reading uninitialized memory (e.g., `mem::uninitialized`, misuse of `MaybeUninit`)
- Producing an **invalid value**: `bool` not 0/1, invalid `enum` discriminant, `char` out of range, null/dangling reference, non-UTF-8 `str` (via `from_utf8_unchecked` on bad bytes)
- Unwinding across an FFI boundary with the wrong ABI
- Calling a function with the wrong signature/ABI through a pointer
- Double free / freeing with a mismatched allocator
- Breaking a safe type's documented invariant (e.g., `Vec` length > capacity via `set_len`)

### 7.1.2 The soundness contract

A safe API wrapping `unsafe` is **sound** if **no sequence of safe calls by any caller can cause UB**. If a safe function can cause UB with some inputs, the bug is the **safe function** (it should be `unsafe fn`, or must validate inputs). The `unsafe` *block* boundary is where the burden of proof sits, but the *module's* invariants determine correctness (a safe function elsewhere in the module that corrupts a field can break an `unsafe` block's assumptions). So keep the unsafe core small and its module **tightly encapsulated** (private fields).

```
 // The pattern: small unsafe core, safe wrapper
 pub struct MyVec<T> { ptr: NonNull<T>, len: usize, cap: usize }   // private fields
 impl<T> MyVec<T> {
     pub fn get(&self, i: usize) -> Option<&T> {
         if i < self.len {
             // SAFETY: i < len, and elements [0, len) are initialized and valid for the
             // lifetime of &self because ptr is non-null, aligned, owned by this vec.
             Some(unsafe { &*self.ptr.as_ptr().add(i) })
         } else { None }
     }
 }
```

## 7.2 How to question every `unsafe` block (review protocol)

When you (or an AI) produce or encounter `unsafe`, run this checklist. If any answer is unclear, **stop and escalate**.

```
 For each `unsafe { ... }`:
 ┌───────────────────────────────────────────────────────────────────────────┐
 │ 1. WHY is unsafe needed here? Is there a safe alternative (std method,   │
 │    well-audited crate, restructuring, a different data layout)?           │
 │ 2. Is there a `// SAFETY:` comment stating EXACTLY which invariants hold │
 │    and WHY they hold at this point?                                       │
 │ 3. Is the unsafe block MINIMAL (just the operation, not a whole fn)?      │
 │ 4. Can a safe caller violate the preconditions? (soundness) If yes, the   │
 │    function must be `unsafe fn` with a `# Safety` doc section.            │
 │ 5. Pointers: non-null? aligned? dangling? in-bounds? valid for the        │
 │    required lifetime? initialized? exclusive/aliasing correct?            │
 │ 6. Types: invalid bit patterns possible? (transmute, from_raw_parts)      │
 │ 7. Lifetimes: is any lifetime being fabricated/extended (unbounded        │
 │    lifetimes from raw pointers)? Does the output outlive its owner?       │
 │ 8. Aliasing: any &mut created while other pointers/references still used? │
 │ 9. Panic safety: if code between steps panics, is state still valid?      │
 │    (partially initialized buffers, double drops on unwinding)             │
 │10. Threads: is Send/Sync correct? Any shared mutable state without sync?  │
 │11. Drop: ownership transferred exactly once? No double free / leak?       │
 │12. Is it TESTED under Miri (and fuzzed / loom if concurrent)?             │
 │13. Is there a BENCHMARK proving the safe version is too slow?             │
 └───────────────────────────────────────────────────────────────────────────┘
```

Red flags (call an expert or reject):
- `transmute` between types with different layouts or lifetimes
- `static mut` (prefer `OnceLock`, `Mutex`, atomics)
- `unsafe impl Send/Sync for T` with no written argument
- `from_raw_parts`, `get_unchecked`, `set_len`, `assume_init`, `str::from_utf8_unchecked` without a proof
- `mem::forget`/`ManuallyDrop`/`Box::from_raw` juggling
- Casting `&T` to `&mut T` (always UB unless via `UnsafeCell`)
- Returning references with arbitrary lifetimes (`&'a T` from a raw pointer with unconstrained `'a`)
- "It works on my machine" as the justification
- `unsafe` used purely "for performance" with no measurement
- Self-referential structs written by hand (use `Pin` correctly, or crates designed for it)
- Large `unsafe` blocks mixing logic and unsafety

Good practices:
```rust
#![forbid(unsafe_code)]          // in crates that should contain none (compiler-enforced)
#![deny(unsafe_op_in_unsafe_fn)] // require explicit unsafe blocks even inside unsafe fns
#![warn(clippy::undocumented_unsafe_blocks)]  // require SAFETY comments
```
- Wrap unsafe in the **smallest possible module** with a safe API.
- Prefer existing audited abstractions: `bytes`, `crossbeam`, `parking_lot`, `smallvec`, `bytemuck` (safe casting of POD types), `zerocopy`, `slotmap`, `typed-arena`.
- Measure `cargo geiger` for unsafe in dependencies.
- Test under **Miri**, sanitizers, and **fuzzing**; model concurrency with **loom**.

## 7.3 Raw pointers, quickly

```rust
let mut x = 10;
let p1 = &x as *const i32;          // creating raw pointers is SAFE
let p2 = &mut x as *mut i32;
unsafe {
    *p2 += 1;                       // dereferencing is UNSAFE
    println!("{}", *p1);            // (but here this particular aliasing is questionable! see below)
}
```
- Raw pointers may be null, dangling, unaligned; no lifetime tracking; no `Drop`.
- Aliasing rules still apply when you create **references** from them (`&*p`, `&mut *p`). Prefer staying in raw-pointer land for a while (use `ptr::addr_of!`, `.add()`, `ptr::read/write`) and convert to references only when you can prove validity.
- `NonNull<T>`: non-null raw pointer (enables niche optimization; used by `Vec`, `Box`).
- `MaybeUninit<T>`: the correct way to handle uninitialized memory.
- `UnsafeCell<T>`: the *only* legal way to get interior mutability; `Cell`, `RefCell`, `Mutex`, atomics are built on it.

## 7.4 FFI (Foreign Function Interface)

FFI connects Rust to code in other languages (typically C ABI): calling C libraries from Rust, or exposing Rust to C/Python/Node/Java/etc.

### 7.4.1 Calling C from Rust

```rust
use std::ffi::{CStr, CString, c_char, c_int};

unsafe extern "C" {
    fn strlen(s: *const c_char) -> usize;
    fn abs(x: c_int) -> c_int;
}

fn c_len(s: &str) -> Result<usize, std::ffi::NulError> {
    let c = CString::new(s)?;                 // adds NUL terminator; errors if interior NUL
    // SAFETY: `c` is a valid NUL-terminated string that outlives the call.
    Ok(unsafe { strlen(c.as_ptr()) })
}
```
(In older editions the block is written `extern "C" { ... }`; the `unsafe extern` form is required in newer editions. Check your edition.)

### 7.4.2 Exposing Rust to C

```rust
#[unsafe(no_mangle)]                         // older editions: #[no_mangle]
pub extern "C" fn add(a: i32, b: i32) -> i32 { a + b }

#[repr(C)]
pub struct Point { pub x: f64, pub y: f64 }  // stable C layout
```
Tools: `bindgen` (generate Rust bindings from C headers), `cbindgen` (generate C headers from Rust), `cxx` (safe C++ interop), `PyO3` (Python), `napi-rs` (Node), `uniffi` (multi-language), `jni`.

### 7.4.3 FFI hazards (what goes wrong)

```
 Rust world                     |   C world
 ------------------------------ | -------------------------------------------
 String/&str (UTF-8, len)       |   char* (NUL-terminated, encoding unknown)
 Vec<T>, Box<T>, Rc<T> layout   |   NOT FFI-safe: layout unspecified
 Option<Box<T>> / Option<&T>    |   OK: null pointer optimization = nullable ptr
 enums with data                |   not C-compatible; use #[repr(C)] / #[repr(u8)] fieldless enums
 panics (unwind)                |   MUST NOT cross into C (UB); catch_unwind or abort
 ownership via Drop             |   manual free: who allocates must free (same allocator!)
 lifetimes & borrowck           |   none: dangling pointers are on YOU
 threads Send/Sync              |   library may not be thread-safe; read its docs
 Result for errors              |   integer error codes / errno / out-params
```

Checklist for FFI boundaries:
1. **Layout:** only `#[repr(C)]` structs, primitive types (`c_int`, `c_char`...), raw pointers, `Option<extern fn>`, `Option<NonNull<T>>` cross the boundary. Never `Vec`, `String`, `&str`, trait objects.
2. **Strings:** `CString` (Rust->C) keeps the buffer alive; `CStr::from_ptr` (C->Rust) requires a valid NUL-terminated pointer; then validate UTF-8 (`to_str()` returns `Result`).
3. **Ownership protocol:** document who frees what. Memory allocated by Rust must be freed by Rust (`Box::from_raw`, a provided `free_xxx` function); memory from C's `malloc` freed by C's `free`. Mixing allocators is UB.
4. **Panics:** wrap exported functions with `std::panic::catch_unwind` and convert to error codes; use `extern "C-unwind"` only when you intend unwinding across the boundary and both sides support it.
5. **Null checks:** C may pass null; check before dereferencing.
6. **Lifetimes:** pointers handed to C must stay valid as long as C uses them; the pinned data must not move or be dropped. Callback user-data pointers must outlive the registration.
7. **Threading:** know which thread callbacks run on; ensure `Send`/`Sync` justified; synchronization on shared state.
8. **Safe wrapper:** build an idiomatic safe Rust type (`struct Foo { raw: NonNull<ffi::foo_t> }` with `impl Drop` calling `foo_free`) so the rest of the program never sees raw pointers. Put raw bindings in a `*-sys` crate and the safe API in the main crate (the community convention).
9. **Error handling:** translate error codes into `Result`; check return values *every* call.
10. **Versioning/ABI:** link against the right library version, handle `build.rs` linking (`cargo:rustc-link-lib`), pkg-config, static vs dynamic, cross-compilation.
11. **Sanitize at the boundary:** treat all data from foreign code as untrusted (lengths, enum values, string contents).

```
 Recommended structure
   my-thing-sys/   (raw bindgen output; unsafe extern fns; no logic)
        ▲
   my-thing/       (safe wrapper: RAII Drop, Result errors, lifetimes, Send/Sync reasoning)
        ▲
   your app        (100% safe Rust; #![forbid(unsafe_code)])
```

## 7.5 When to call an expert

You do not need to *write* `unsafe` to be a strong Rust engineer, but you must be able to **recognize when a decision needs a specialist**. Escalate (to a teammate who owns unsafe/systems code, a security reviewer, or an external audit) when:

- The code implements a **lock-free / atomics-based** structure, custom synchronization, or `unsafe impl Send/Sync`.
- It builds a **custom collection, allocator, arena, or self-referential type** with raw pointers.
- It involves **`transmute`, `MaybeUninit`, `unions`, `Pin` projections, or uninitialized memory**.
- It is an **FFI boundary** to a non-trivial C/C++ library, or exposes Rust to other languages, especially with callbacks, threads, or complex ownership transfer.
- It's an **`async` runtime internal**, waker/executor implementation, or custom `Future` with manual `poll`.
- The code runs in a **security-critical** context (crypto, parsing untrusted binary formats, sandbox boundaries, kernel/embedded/driver code).
- Miri/sanitizers report something you **cannot explain** (never just "fix until green").
- You find yourself writing `unsafe` **"to make the borrow checker shut up"**. Instead: restructure, use indices, `Rc/Arc`, `RefCell`, `split_at_mut`, `mem::take`, or ask for design help.
- An AI proposes an `unsafe` solution with a hand-wavy justification.
- There's a **performance claim** without a benchmark.

What to bring to the expert: the invariant you believe holds, the `// SAFETY:` reasoning, the minimal failing/Miri output, and the safe alternative you tried.

The Rustonomicon (the "book of unsafe Rust"), the Rust Reference's UB section, the Unsafe Code Guidelines, and `std`'s own `# Safety` docs are the authoritative references.

---

# 8. Review Checklists and a Study Plan

## 8.1 Master "think before you code" flow

```
 ┌─────────────────────────────────────────────────────────────────────────┐
 │ 1. MODEL THE DOMAIN: what are the valid states? -> enums, newtypes,     │
 │    smart constructors, typestate. Make illegal states unrepresentable.  │
 │ 2. OWNERSHIP: who owns each value? who borrows? how long? Prefer owned  │
 │    data in long-lived structs; &T in function params.                   │
 │ 3. ERRORS: which failures are expected? typed (lib) vs anyhow (app);    │
 │    retryable vs permanent; where is it logged/handled?                  │
 │ 4. BOUNDARIES: crates/modules, ports (traits), DTO <-> domain mapping.  │
 │ 5. CONCURRENCY: do I need it? CPU (rayon) vs I/O (async). Shared state  │
 │    or message passing? Bounds, timeouts, cancellation, shutdown.        │
 │ 6. RESOURCES: pools, queues, limits, backpressure, memory per request.  │
 │ 7. OBSERVABILITY: spans, structured logs, metrics, request IDs.         │
 │ 8. SECURITY: untrusted inputs, authz, secrets, deps, DoS bounds.        │
 │ 9. PERFORMANCE: right data structure; measure before optimizing.        │
 │10. VERIFY: tests (unit/integration/property), fuzz parsers, clippy,     │
 │    fmt, audit, Miri for unsafe. Verify every crate and API against docs.│
 └─────────────────────────────────────────────────────────────────────────┘
```

## 8.2 Reviewing AI-generated Rust: fast triage list

```
 [ ] Does it compile with no warnings? clippy -D warnings clean?
 [ ] Every dependency verified to exist, be legitimate and maintained (§6.3)?
 [ ] Any `unsafe`? -> run the §7.2 protocol or reject.
 [ ] Any `.unwrap()/.expect()` on input-dependent values?
 [ ] Any `.clone()` that hides a design problem or sits in a hot loop?
 [ ] Any Arc<Mutex<_>> / Rc<RefCell<_>> that a simpler ownership design avoids?
 [ ] Locks held across .await? std blocking calls in async? unbounded channels/spawns?
 [ ] What happens on cancellation / timeout / shutdown at each .await?
 [ ] Are errors typed/contextual, logged once, mapped at boundaries, secrets not leaked?
 [ ] Are inputs validated and bounded? Integer overflow / indexing / slicing safe?
 [ ] Are invalid states representable? Stringly/boolly-typed APIs?
 [ ] Public API minimal, documented, SemVer-conscious, dependency types not leaked?
 [ ] Tests meaningful (edge cases, errors, properties), not just happy-path?
 [ ] Is the performance claim measured? Is the data structure appropriate?
```

## 8.3 Common compiler errors decoded

| Error | Meaning | Typical fix |
|-------|---------|-------------|
| E0382 borrow of moved value | used after move | borrow, clone, or restructure |
| E0499 two mutable borrows | overlapping `&mut` | narrow scopes, split borrows, indices |
| E0502 mutable while immutable borrowed | `&` alive across mutation | finish using `&` first; collect then mutate |
| E0505 move out while borrowed | moved something still referenced | reorder; clone; restructure |
| E0506 assign to borrowed value | writing while a reference exists | end borrow first |
| E0597 value does not live long enough | reference outlives owner | extend owner's scope or return owned data |
| E0106 missing lifetime specifier | ambiguous reference lifetimes | add `'a` or return owned |
| E0277 trait bound not satisfied | missing impl/bound (`Send`, `Display`, `Sized`...) | add bound/derive/impl, or change type |
| E0308 mismatched types | type mismatch | convert (`into`, `as`, `?`), check generics |
| E0373 closure may outlive function | closure borrows local | `move` closure / `Arc` |
| E0507 cannot move out of borrowed content | moving from `&T`/index | `clone`, `take`, `mem::replace`, `Option::take` |
| E0599 no method found | trait not in scope / wrong type | `use Trait;` or fix type |
| "future cannot be sent between threads" | non-`Send` value held across `.await` | drop guard/Rc before await; use `Send` types |
| "`T` doesn't implement `Debug`/`Display`" | missing formatting trait | `derive(Debug)` / impl |
| "the trait `Sized` is not implemented for `[T]`/`str`/`dyn Trait`" | unsized type by value | use `&`/`Box`/`Rc` |

Reading errors: start at the **first** error; read the labeled spans ("first borrow occurs here", "later used here"); `rustc --explain E0502` gives a long explanation; `cargo clippy` often adds fix suggestions.

## 8.4 Glossary

- **ABI:** binary calling convention between compiled code.
- **Aliasing:** multiple pointers/references to the same memory.
- **Amortized:** average cost over a sequence of operations.
- **Backpressure:** signaling producers to slow down when consumers are saturated.
- **Cancellation safety:** dropping a future at any `.await` leaves state consistent.
- **Coherence / orphan rule:** at most one trait impl per (trait, type); you must own the trait or the type.
- **Deref coercion:** automatic `&String -> &str`, `&Vec<T> -> &[T]`, `&Box<T> -> &T`.
- **DST (dynamically sized type):** `str`, `[T]`, `dyn Trait`; used behind pointers.
- **Fat pointer:** pointer + metadata (length or vtable).
- **Idempotent:** performing it multiple times has the same effect as once.
- **Interior mutability:** mutation through `&` using runtime/atomic checks.
- **Monomorphization:** generating specialized code per concrete generic type.
- **NLL:** non-lexical lifetimes; borrows end at last use.
- **Niche optimization:** reusing invalid bit patterns (e.g., null) to store enum tags.
- **Object safety / dyn compatibility:** whether a trait can be made into `dyn Trait`.
- **RAII:** resources tied to object lifetime, released in `Drop`.
- **Soundness:** safe code can't cause UB.
- **Typestate:** encoding a state machine in type parameters.
- **UB:** undefined behavior.
- **Vtable:** table of function pointers for dynamic dispatch.

## 8.5 A staged study plan

```
 Stage 1  (foundations)         Ownership/borrowing/lifetimes, structs/enums/match,
          2-4 weeks             Option/Result/?, traits/generics, collections/iterators.
          Practice: Rustlings, "The Rust Book", small CLI tools (grep clone, todo app).

 Stage 2  (fluency)             Closures, smart pointers, error handling (thiserror/anyhow),
          3-5 weeks             modules/crates/features/workspaces, testing, clippy/rustfmt.
          Practice: library crate with docs + tests; parse a file format; "Rust by Example".

 Stage 3  (type-driven design)  Newtypes, typestate, builders, enums for state, API guidelines.
          2-3 weeks             Practice: redesign an earlier project so invalid states don't compile.

 Stage 4  (concurrency)         Threads, channels, Mutex/RwLock/atomics (concept), rayon,
          4-6 weeks             then async + Tokio, select!, cancellation, graceful shutdown.
          Practice: chat server, job queue with backpressure, web service with axum + sqlx.

 Stage 5  (production)          tracing, metrics, config, retries/timeouts, transactions,
          4-6 weeks             security checklist, Docker/CI, cargo audit/deny.
          Practice: full service with Postgres, outbox worker, load test, flamegraph.

 Stage 6  (performance)         Complexity, cache behavior, criterion, flamegraph, allocation profiling.
          ongoing               Practice: optimize a hot path only after measuring.

 Stage 7  (verification/unsafe) proptest, fuzzing, Miri, loom; read the Rustonomicon;
          ongoing               study std's unsafe code; review (don't necessarily write) unsafe.
```

Recommended reading (verify current editions and availability yourself):
- *The Rust Programming Language* ("the Book")
- *Rust by Example*, *Rustlings* (exercises)
- *Rust API Guidelines*
- *The Rustonomicon* (unsafe)
- *Rust Atomics and Locks* (Mara Bos)
- *Asynchronous Programming in Rust* (async book) and the Tokio tutorial
- *Zero To Production In Rust* (Luca Palmieri): production web service design
- *Effective Rust* (David Drysdale), *Rust for Rustaceans* (Jon Gjengset)
- The Rust Reference, std docs, docs.rs for each crate you use

## 8.6 One-page mental model summary

```
 VALUES        owned (move, Drop)  |  borrowed (&T shared, &mut T unique)  |  lifetimes relate borrows to owners
 TYPES         structs=AND, enums=OR; encode valid states; newtypes; typestate
 ABSTRACTION   traits: generics (static, fast, monomorphized) vs dyn (vtable, flexible)
 ERRORS        Result + ?, thiserror (libs), anyhow (apps), panic only for bugs
 MEMORY        stack cheap; heap costs; clone explicit; Box/Rc/Arc/RefCell/Mutex only when justified
 CONCURRENCY   Send/Sync prove no data races; prefer channels/actors; async for I/O, threads/rayon for CPU
 ASYNC TRAPS   blocking in async | locks across .await | cancellation at every .await | unbounded queues | no timeouts
 ARCHITECTURE  dependencies point inward; ports=traits; adapters at edges; validate once at the boundary
 PRODUCTION    timeouts, bounded queues, retries w/ backoff+jitter+idempotency, transactions, tracing, least privilege
 PERFORMANCE   measure first; data layout > micro-tricks; reduce allocations; right data structure
 VERIFY        tests + proptest + fuzz + clippy + fmt + audit + Miri; verify every crate and API against real docs
 UNSAFE        5 superpowers; minimal, encapsulated, documented, Miri-tested; when unsure, ask an expert
```

---

*End of guide. Treat every code sample as a teaching sketch: check API names, crate versions, and feature flags against the documentation for the toolchain and crate versions you actually use.*

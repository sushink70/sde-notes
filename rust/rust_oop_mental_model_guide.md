# Rust for OOP Developers: The Complete Mental-Model Guide

> **Goal:** Not to memorize syntax, but to *rewire your thinking*. When you finish this guide you should be able to look at a design problem you would solve with classes in Java/C++/C#/Python/TypeScript and immediately know the idiomatic Rust shape for it, and *why*.

---

## Table of Contents

1. [The One Big Idea: Data and Behavior Are Separate](#1-the-one-big-idea-data-and-behavior-are-separate)
2. [The Mapping Table (and Why It Is Only a Starting Point)](#2-the-mapping-table)
3. [Prerequisite Mental Model: Ownership, Borrowing, Moves](#3-prerequisite-mental-model-ownership-borrowing-moves)
4. [Classes → `struct` / `enum` + `impl`](#4-classes--struct--enum--impl)
5. [Interfaces → Traits](#5-interfaces--traits)
6. [Encapsulation → Modules, `pub` and Privacy](#6-encapsulation--modules-pub-and-privacy)
7. [Polymorphism → Generics (static) and `dyn` (dynamic)](#7-polymorphism--generics-static-and-dyn-dynamic)
8. [Inheritance → Composition + Traits](#8-inheritance--composition--traits)
9. [Things OOP Programmers Reach For (and the Rust Answer)](#9-things-oop-programmers-reach-for-and-the-rust-answer)
10. [Design Patterns in Rust](#10-design-patterns-in-rust)
11. [A Real Architecture: Hexagonal / Ports-and-Adapters in Rust](#11-a-real-architecture-hexagonal--ports-and-adapters-in-rust)
12. [Decision Flowcharts: What Do I Use When?](#12-decision-flowcharts-what-do-i-use-when)
13. [Common Pitfalls for OOP Converts](#13-common-pitfalls-for-oop-converts)
14. [Cheat Sheet](#14-cheat-sheet)
15. [Exercises to Cement the Model](#15-exercises-to-cement-the-model)

---

## 1. The One Big Idea: Data and Behavior Are Separate

In classic OOP, a **class** is a single bundle that does *five* jobs at once:

```
        ┌─────────────────────────── CLASS ───────────────────────────┐
        │                                                             │
        │  1. Data layout        (fields)                             │
        │  2. Behavior           (methods)                            │
        │  3. Contract/Interface (what callers can rely on)           │
        │  4. Access control     (private/protected/public)           │
        │  5. Reuse hierarchy    (extends / inheritance)              │
        │                                                             │
        └─────────────────────────────────────────────────────────────┘
```

Rust **unbundles** these five jobs and gives each its own dedicated tool:

```
   OOP (one tool)                       RUST (five tools)
┌───────────────────┐        ┌──────────────────────────────────────────┐
│                   │        │ 1. Data layout    →  struct / enum       │
│                   │        │ 2. Behavior       →  impl blocks         │
│      CLASS        │  ───►  │ 3. Contract       →  trait               │
│                   │        │ 4. Access control →  module + pub        │
│                   │        │ 5. Reuse          →  composition + trait │
└───────────────────┘        │                     default methods +    │
                             │                     generics             │
                             └──────────────────────────────────────────┘
```

**Why this matters for thinking:** In Rust you ask five separate questions, in this order:

1. *What data do I hold?* → `struct` or `enum`
2. *What can that data do?* → `impl Type { ... }`
3. *What abilities do different types share?* → `trait`
4. *What may outsiders see or touch?* → module boundaries + `pub`
5. *How do I reuse behavior?* → contain the thing (composition), implement the trait, or write generic code

Once you internalize that these are *independent decisions*, a huge amount of Rust "design friction" disappears. You stop looking for "the class" and start picking the right small tool.

### Second Big Idea: Rust Is Built Around Ownership

OOP languages are built around *objects with identity living on a garbage-collected heap, referenced freely*. Rust is built around **who owns each value and for how long**. Almost every design decision (why no inheritance of state, why `&self` vs `&mut self`, why `Box<dyn Trait>`, why `Rc<RefCell<T>>` is a smell-but-sometimes-necessary) flows from this. Section 3 gives the minimum you need.

---

## 2. The Mapping Table

| OOP concept        | Rust equivalent                          | Key difference                                                                 |
|--------------------|------------------------------------------|--------------------------------------------------------------------------------|
| Classes            | `struct` / `enum` + `impl`               | Data and methods are declared separately; enums carry data (sum types)         |
| Interfaces         | Traits                                   | Traits can have default methods, associated types/consts; implemented *separately* from the type definition; can be implemented for types you don't own (within coherence rules) |
| Encapsulation      | `pub` / private visibility               | Privacy is **module-scoped**, not class-scoped                                  |
| Polymorphism       | Trait objects (`dyn`) or generics        | Two flavors: **static** dispatch (monomorphization, zero-cost) and **dynamic** dispatch (vtable) – you *choose* |
| Inheritance        | Composition + traits                     | There is **no** struct inheritance. Reuse via fields, delegation, default trait methods, generics |

Extra rows worth knowing (we cover all of these later):

| OOP concept                | Rust equivalent                                                        |
|----------------------------|------------------------------------------------------------------------|
| Constructors               | Associated functions (`Type::new`), `Default`, builders, `From`        |
| Destructors / finalizers   | `Drop` trait (deterministic, RAII)                                     |
| `this` / `self`            | `self`, `&self`, `&mut self` (explicit, with ownership meaning)        |
| Static methods/fields      | Associated functions / associated consts / `static` items              |
| Abstract class             | Trait with default methods (+ composition for state)                   |
| `null`                     | `Option<T>`                                                            |
| Exceptions                 | `Result<T, E>` and `panic!` (for bugs only)                            |
| Method overloading         | Different method names, or generics/traits (`From`, `Into`, etc.)      |
| Operator overloading       | Operator traits (`Add`, `Mul`, `Index`, ...)                           |
| `instanceof` / downcast    | `match` on enums; `Any::downcast_ref` for `dyn Any` (rare)             |
| Generics / templates       | Generics with trait bounds                                             |
| Visitor / double-dispatch  | `match` on enums (usually far simpler)                                 |
| Singleton                  | `static` + `OnceLock`/`LazyLock`, or just pass a reference             |
| Garbage collector          | Ownership + RAII (`Drop`), `Rc`/`Arc` where sharing is needed          |
| Reflection                 | Mostly absent; macros (compile-time) fill the gap                      |
| Annotations / attributes   | Attributes (`#[derive]`) and procedural macros                         |
| Dependency injection       | Generics over traits, or `Box<dyn Trait>` / `Arc<dyn Trait>` fields     |

---

## 3. Prerequisite Mental Model: Ownership, Borrowing, Moves

You can't understand Rust's OOP story without this. Short version:

### 3.1 The three rules

1. Every value has exactly **one owner** (a variable, a field, a collection slot).
2. When the owner goes out of scope, the value is **dropped** (destructor runs, memory freed).
3. You can lend access via **references**: any number of shared `&T` **or** exactly one exclusive `&mut T`, never both at once.

### 3.2 Moves vs copies vs clones

```rust
let a = String::from("hi");
let b = a;          // MOVE: ownership transfers; `a` is no longer usable
// println!("{a}"); // ERROR: borrow of moved value

let x = 5;
let y = x;          // COPY: i32 implements Copy; both usable

let c = b.clone();  // CLONE: explicit deep copy; both usable
```

| Operation | Cost        | Original still usable? | Trait   |
|-----------|-------------|------------------------|---------|
| Move      | memcpy (shallow, bitwise) | No (for non-`Copy`) | —       |
| Copy      | memcpy      | Yes                    | `Copy`  |
| Clone     | arbitrary (maybe heap alloc) | Yes         | `Clone` |

### 3.3 Why this matters for OOP

In Java/Python, `obj2 = obj1` makes **two references to one heap object**. In Rust, `obj2 = obj1` **moves** it. That's why you'll see three different ways a method receives its "this":

```
        self       →  takes ownership   (consumes the object; "this" is moved in)
        &self      →  shared borrow     (read-only access)
        &mut self  →  exclusive borrow  (read/write access)
```

This is the single most important new thing in method design. It makes the *effect of a method on its receiver part of its signature*.

### 3.4 Where do values live? Stack vs heap

```
 STACK (fast, fixed-size, automatic)          HEAP (flexible, explicit allocation)
┌──────────────────────────────┐             ┌──────────────────────────────┐
│ let n: i32 = 5               │             │ Box<T>   – one owned value   │
│ let p: Point = Point{..}     │             │ Vec<T>   – growable array    │
│ let r: &Point = &p           │             │ String   – growable UTF-8    │
│ let b: Box<Point>  ──────────┼──points to─►│ Rc<T>/Arc<T> – shared owner  │
└──────────────────────────────┘             └──────────────────────────────┘
```

In Java every object is on the heap. In Rust a `struct` is **by default a plain value on the stack (or inline inside whatever contains it)**. You opt into the heap with `Box`, `Vec`, `String`, `Rc`, `Arc`. This is why Rust structs are cheap, and why "an array of objects" is a contiguous block of data rather than an array of pointers.

---

## 4. Classes → `struct` / `enum` + `impl`

### 4.1 Anatomy: a class split into two declarations

**Java/C#-style class:**

```java
class Account {
    private String owner;
    private long balanceCents;

    Account(String owner) { this.owner = owner; this.balanceCents = 0; }

    void deposit(long cents) { balanceCents += cents; }
    long balance() { return balanceCents; }
}
```

**Rust:**

```rust
pub struct Account {            // 1) DATA
    owner: String,              //    fields are private by default
    balance_cents: i64,
}

impl Account {                  // 2) BEHAVIOR
    pub fn new(owner: String) -> Self {          // associated function (no self)
        Self { owner, balance_cents: 0 }
    }

    pub fn deposit(&mut self, cents: i64) {      // method: &mut self
        self.balance_cents += cents;
    }

    pub fn balance(&self) -> i64 {               // method: &self
        self.balance_cents
    }
}
```

Visual mapping:

```
 class Account { ... }                       struct Account { ... }   ← what it IS
        │                                    impl   Account { ... }   ← what it DOES
        │
        ├── fields  ───────────────────────► struct body
        ├── constructor ───────────────────► associated fn `new` (just a convention)
        ├── instance methods ──────────────► fn foo(&self / &mut self / self)
        └── static methods ────────────────► fn foo() (no self parameter)
```

### 4.2 The three kinds of structs

```rust
// 1) Named-field struct (the "normal class" shape)
struct User { name: String, age: u32 }

// 2) Tuple struct (positional fields). Great for the NEWTYPE pattern.
struct Meters(f64);
struct Rgb(u8, u8, u8);

// 3) Unit struct (no data). Used as markers, or to implement traits on "nothing".
struct Marker;
```

**Newtype pattern**: wrapping a primitive in a tuple struct gives you a *distinct type* at zero runtime cost. `Meters(3.0)` and `Feet(3.0)` can't be mixed up. In OOP you'd have made a class; in Rust it's a single line and compiles away.

### 4.3 Memory layout: what a struct actually looks like

```rust
struct User {
    name: String,      // ptr + capacity + len  = 24 bytes on 64-bit
    age: u32,          // 4 bytes (+ padding)
    tags: Vec<String>, // ptr + capacity + len  = 24 bytes
}
let u = User { name: "Ada".into(), age: 36, tags: vec!["admin".into()] };
```

```
 STACK                                                    HEAP
┌─────────────────────────────────────────┐
│ u: User                                 │
│ ┌─────────────────────────────────────┐ │          ┌──────────────┐
│ │ name.ptr  ─────────────────────────────┼────────►│ 'A' 'd' 'a'  │
│ │ name.cap  = 3                       │ │          └──────────────┘
│ │ name.len  = 3                       │ │
│ ├─────────────────────────────────────┤ │          ┌─────────────────────┐
│ │ age       = 36   (+4 bytes padding) │ │      ┌──►│ String{ptr,cap,len} │──►"admin"
│ ├─────────────────────────────────────┤ │      │   └─────────────────────┘
│ │ tags.ptr  ─────────────────────────────┼──────┘      (Vec's buffer)
│ │ tags.cap  = 1                       │ │
│ │ tags.len  = 1                       │ │
│ └─────────────────────────────────────┘ │
└─────────────────────────────────────────┘
   ▲
   └─ The struct itself is ONE contiguous block. No object header, no vtable pointer,
      no GC metadata. Fields are laid out inline (Rust may reorder them to minimize
      padding unless you use #[repr(C)]).
```

Key takeaways:
- **No hidden object header** (Java has ~12–16 bytes per object; Rust has none).
- **No hidden vtable pointer** in the struct (C++ puts one in every polymorphic object; Rust puts it in the *reference*, see §7.4).
- Heap data is held through owning pointers inside the struct; when `u` is dropped, `Drop` runs recursively and frees `name`, `tags`, etc. **automatically and deterministically**.

### 4.4 `impl` blocks in depth

#### 4.4.1 Associated functions vs methods

```rust
impl Account {
    // Associated function: NO self. Called as Account::new(...)
    pub fn new(owner: String) -> Self { ... }

    // Method: first param is some form of self. Called as acct.deposit(...)
    pub fn deposit(&mut self, cents: i64) { ... }
}
```

`Self` (capital S) = the type being implemented. `self` (lowercase) = the instance.

#### 4.4.2 The receiver forms: *the* design decision

| Receiver               | Meaning                                  | Analogy in other languages        | Use when |
|------------------------|------------------------------------------|-----------------------------------|----------|
| `&self`                | Read-only borrow                         | `const` method (C++), pure getter | Reading, computing, formatting |
| `&mut self`            | Exclusive mutable borrow                 | Regular mutating method           | Changing state, keeping the object alive |
| `self`                 | **Takes ownership**, object is consumed  | Move-out; "this is now invalid"   | Builders, conversions (`into_*`), finalizers, state transitions |
| `mut self`             | Takes ownership and may mutate locally   | Builder chaining                  | Builder methods that return `Self` |
| `self: Box<Self>`      | Consumes a boxed value                   | —                                 | State pattern, `dyn` consuming methods |
| `self: Rc<Self>` / `Arc<Self>` | Needs the shared pointer         | —                                 | Methods that must keep the object alive/shared |
| `self: &Rc<Self>`      | Borrow of the `Rc`                       | —                                 | Rare |
| `self: Pin<&mut Self>` | Pinned receiver                          | —                                 | Async/futures internals |

**Naming conventions that encode the receiver** (the standard library follows these):

| Prefix  | Receiver typically | Cost    | Example |
|---------|--------------------|---------|---------|
| `as_`   | `&self`            | free    | `as_str()`, `as_bytes()` |
| `to_`   | `&self`            | expensive (allocates/copies) | `to_string()`, `to_vec()` |
| `into_` | `self`             | consumes | `into_bytes()`, `into_iter()` |
| `is_`/`has_` | `&self`       | free, returns `bool` | `is_empty()` |
| `get`/`get_mut` | `&self`/`&mut self` | free, returns `Option` | `get(i)` |

#### 4.4.3 Consuming methods enable *compile-time state machines*

```rust
struct Connection { /* ... */ }
struct ClosedConnection;

impl Connection {
    // Consumes the connection. After calling, you CANNOT use it anymore.
    // The compiler enforces "can't use a closed connection".
    pub fn close(self) -> ClosedConnection {
        // flush, release resources...
        ClosedConnection
    }
}

let c = Connection { };
let closed = c.close();
// c.send(..);   // COMPILE ERROR: `c` moved. Use-after-close is impossible.
```

In OOP, "use after close" is a *runtime* bug. In Rust, it's a *compile error*. This is a recurring theme: **move semantics let you encode lifecycle in the type system.**

#### 4.4.4 Multiple `impl` blocks, and conditional methods

You can have as many `impl` blocks as you like (in the same crate), including ones that only apply under certain bounds:

```rust
struct Wrapper<T> { inner: T }

impl<T> Wrapper<T> {                     // for ALL T
    fn new(inner: T) -> Self { Self { inner } }
}

impl<T: std::fmt::Display> Wrapper<T> {  // ONLY when T: Display
    fn show(&self) -> String { format!("[{}]", self.inner) }
}
```

`Wrapper<i32>` has `show`; `Wrapper<Vec<u8>>` doesn't (Vec<u8> isn't `Display`). That's something no mainstream class system gives you so cleanly.

#### 4.4.5 Associated constants and statics

```rust
impl Circle {
    pub const PI_ISH: f64 = 3.14159;       // associated const (like `static final`)
    pub const UNIT: Circle = Circle { r: 1.0 };
}
let x = Circle::PI_ISH;
```

Mutable "static fields" don't exist per type; use a module-level `static` with interior mutability (`AtomicUsize`, `Mutex`, `OnceLock`) if you truly need global state.

### 4.5 Constructors: there are none (and that's a feature)

Rust has no special constructor syntax. The convention is an associated function that returns `Self`:

```rust
impl Point {
    pub fn new(x: f64, y: f64) -> Self { Self { x, y } }       // main constructor
    pub fn origin() -> Self { Self { x: 0.0, y: 0.0 } }        // named constructor
    pub fn from_polar(r: f64, theta: f64) -> Self {            // another named one
        Self { x: r * theta.cos(), y: r * theta.sin() }
    }
}
```

Advantages over language-level constructors:
- **Named** constructors (replaces overload-based confusion like `new Foo(true, 3)`).
- **Can fail**: return `Result<Self, Error>` or `Option<Self>` — no half-built objects, no throwing from constructors.
- **No uninitialized state**: struct literals require *every* field. There's no "default-initialized" surprise.

```rust
impl Email {
    pub fn parse(s: &str) -> Result<Self, EmailError> {
        if s.contains('@') { Ok(Self(s.to_owned())) } else { Err(EmailError::Missing) }
    }
}
// An `Email` value can only exist if validation passed = "parse, don't validate".
```

#### Standard constructor-ish traits

| Trait / Mechanism | Purpose | Example |
|---|---|---|
| `Default` | Zero/empty/"sensible" value | `#[derive(Default)]`, `Foo::default()`, `..Default::default()` |
| `From<T>` / `Into<U>` | Infallible conversion | `String::from("x")`, `let s: String = "x".into()` |
| `TryFrom<T>` / `TryInto<U>` | Fallible conversion | `u8::try_from(300i32)` → `Err` |
| `FromStr` | Parse from string | `"42".parse::<i32>()` |
| `Clone` | Duplicate | `x.clone()` |
| Builder pattern | Many optional params | `Request::builder().url(..).timeout(..).build()` |

Struct update syntax (very handy):

```rust
#[derive(Default, Debug)]
struct Config { host: String, port: u16, verbose: bool, retries: u32 }

let c = Config { port: 8080, ..Default::default() };   // rest take default
```

#### The Builder pattern (replacement for default/named args and telescoping constructors)

```rust
#[derive(Debug)]
pub struct Server { host: String, port: u16, tls: bool }

#[derive(Default)]
pub struct ServerBuilder { host: Option<String>, port: Option<u16>, tls: bool }

impl ServerBuilder {
    pub fn new() -> Self { Self::default() }
    pub fn host(mut self, h: impl Into<String>) -> Self { self.host = Some(h.into()); self }
    pub fn port(mut self, p: u16) -> Self { self.port = Some(p); self }
    pub fn tls(mut self, on: bool) -> Self { self.tls = on; self }
    pub fn build(self) -> Result<Server, &'static str> {
        Ok(Server {
            host: self.host.ok_or("host required")?,
            port: self.port.unwrap_or(443),
            tls:  self.tls,
        })
    }
}

let s = ServerBuilder::new().host("example.com").tls(true).build()?;
```

Notice the builder uses `mut self` → returns `Self`: ownership flows through the chain, no allocation of intermediate objects, and `build(self)` *consumes* the builder so you can't accidentally reuse it.

### 4.6 Destructors: `Drop` and RAII

```rust
struct TempFile { path: std::path::PathBuf }

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);   // runs when value goes out of scope
    }
}

{
    let t = TempFile { path: "/tmp/x".into() };
    // ... use t ...
}   // ← `t` dropped HERE, deterministically. File is deleted.
```

Facts:
- Runs **exactly once**, at a **known point** (end of scope, or `drop(x)` explicitly, or when owner is dropped).
- Fields are dropped **after** the struct's own `drop`, in declaration order.
- You cannot call `x.drop()` directly; use `std::mem::drop(x)` (which just takes ownership and lets it fall out of scope).
- `Copy` types cannot implement `Drop`.
- This is **RAII** (Resource Acquisition Is Initialization) like C++, and it replaces `finally`, `using`, `try-with-resources`, and finalizers. Locks, files, sockets, transactions all use it: `MutexGuard` unlocks when dropped.

```
 scope begins ──► let guard = mutex.lock()   (lock acquired)
                    ... critical section ...
 scope ends   ──► guard dropped              (lock released automatically)
```

### 4.7 Enums: the part of "classes" OOP lacks

A Rust `enum` is a **tagged union / algebraic data type (sum type)**: a value is *exactly one* of several variants, and **each variant can carry different data**.

```rust
enum Shape {
    Circle { radius: f64 },
    Rectangle { w: f64, h: f64 },
    Triangle(f64, f64, f64),
    Point,                          // no data
}

impl Shape {
    fn area(&self) -> f64 {
        match self {                                   // MUST handle every variant
            Shape::Circle { radius }   => std::f64::consts::PI * radius * radius,
            Shape::Rectangle { w, h }  => w * h,
            Shape::Triangle(a, b, c)   => {
                let s = (a + b + c) / 2.0;
                (s * (s - a) * (s - b) * (s - c)).sqrt()
            }
            Shape::Point => 0.0,
        }
    }
}
```

**Mapping to OOP:** an abstract base `Shape` with subclasses `Circle`, `Rectangle`, ... *is* the open-hierarchy version of this. The enum is the **closed** version: all variants are known in one place.

#### Memory layout of an enum

```
 enum Shape (size = tag + largest variant, aligned)

 ┌───────┬──────────────────────────────┐
 │  TAG  │      payload (union)         │
 │ (u8…) │  big enough for the largest  │
 └───────┴──────────────────────────────┘
    0 = Circle      → payload holds f64 radius
    1 = Rectangle   → payload holds f64 w, f64 h
    2 = Triangle    → payload holds f64, f64, f64   ◄── largest variant defines size
    3 = Point       → payload unused

 The compiler may use "niche optimization": e.g. Option<Box<T>> and Option<&T>
 are the SAME size as a plain pointer because None is represented by the null bit pattern.
```

#### Why enums matter so much

1. **Exhaustiveness checking.** Add a variant → compiler flags every `match` that forgot it. In OOP, adding a new subclass silently compiles and may hit a default branch at runtime.
2. **Make illegal states unrepresentable.**

```rust
// OOP-style bug magnet:
struct Request { state: String, response: Option<Response>, error: Option<Error> }
// What does {state:"pending", response:Some, error:Some} mean? Nothing valid.

// Rust:
enum RequestState {
    Pending,
    Done(Response),
    Failed(Error),
}
```

3. **Replace null and exceptions** (the two most famous OOP footguns):

```rust
enum Option<T> { None, Some(T) }          // there is no null
enum Result<T, E> { Ok(T), Err(E) }       // errors are values, not hidden control flow
```

#### Open vs closed: the Expression Problem (key to choosing `enum` vs `trait`)

|                              | Add a **new type** (variant) | Add a **new operation** (function) |
|------------------------------|------------------------------|------------------------------------|
| **Trait objects (OOP)**      | Easy (new `impl`)            | Hard (must edit the trait + every impl) |
| **Enum + match (FP)**        | Hard (touch every `match`)   | Easy (just write a new function)    |

Rule of thumb:
- Set of variants is **fixed and known** (AST nodes, message types, states, protocol packets) → **`enum`**.
- Set of implementors is **open / extensible by others** (plugins, drivers, user-supplied strategies) → **`trait`** (+ `dyn` or generics).

### 4.8 Pattern matching: how you "ask an object what it is"

```rust
match shape {
    Shape::Circle { radius } if radius > 100.0 => println!("huge circle"),
    Shape::Circle { .. }                       => println!("circle"),
    Shape::Rectangle { w, h } if w == h        => println!("square"),
    other                                       => println!("something else: {other:?}"),
}

if let Shape::Circle { radius } = shape { /* only one case */ }
let Shape::Point = shape else { return };       // let-else: bail early
```

This replaces `instanceof` + cast + `switch` + the Visitor pattern in most programs.

### 4.9 Deriving common behavior

Instead of writing boilerplate (`equals`, `hashCode`, `toString`, `clone`), you ask the compiler:

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Default)]
struct Version { major: u32, minor: u32, patch: u32 }
```

| Derive | Gives you | Java/C# analog |
|---|---|---|
| `Debug` | `{:?}` formatting | `toString()` for debugging |
| `Clone` | `.clone()` | `clone()` / copy ctor |
| `Copy` | implicit bitwise copy on assignment | value types / `struct` in C# |
| `PartialEq`, `Eq` | `==`, `!=` | `equals()` |
| `PartialOrd`, `Ord` | `<`, `>`, sorting | `Comparable` |
| `Hash` | usable as `HashMap` key | `hashCode()` |
| `Default` | `T::default()` | no-arg ctor |

(Serialization, e.g. `Serialize`/`Deserialize` from `serde`, works the same way through derive macros.)

### 4.10 Method-call syntax sugar: auto-ref and auto-deref

You write `acct.balance()` regardless of whether `acct` is `Account`, `&Account`, `&mut Account`, `Box<Account>`, or `Rc<Account>`. The compiler *automatically* inserts `&`, `&mut`, or `*` to match the receiver. This is why Rust feels like OOP at the call site even though it's built differently underneath.

```
 acct.balance()  where  fn balance(&self)

 acct: Account         →  Account::balance(&acct)
 acct: &Account        →  Account::balance(acct)
 acct: Box<Account>    →  Account::balance(&*acct)
 acct: Rc<Account>     →  Account::balance(&*acct)
```

---

## 5. Interfaces → Traits

### 5.1 The basic idea

A **trait** declares a set of capabilities (method signatures, and optionally default bodies, associated types and constants). A type **opts in** by writing `impl Trait for Type`.

```rust
trait Shape {
    fn area(&self) -> f64;                       // required
    fn name(&self) -> String { "shape".into() }  // provided (default) method
}

struct Circle { r: f64 }
struct Square { s: f64 }

impl Shape for Circle {
    fn area(&self) -> f64 { std::f64::consts::PI * self.r * self.r }
    fn name(&self) -> String { "circle".into() }  // override default
}
impl Shape for Square {
    fn area(&self) -> f64 { self.s * self.s }
    // uses default `name`
}
```

### 5.2 How traits differ from Java/C# interfaces

| Aspect | Java/C# interface | Rust trait |
|---|---|---|
| Where implemented | Inside the class declaration (`class A implements I`) | **Separately**, in an `impl Trait for Type` block, anywhere in the crate (or in the trait's crate) |
| Implement for types you don't own | Not possible (needs wrapper/adapter) | **Yes**, subject to the orphan rule (§5.9) |
| Implement for primitives | No | Yes: `impl MyTrait for i32` |
| Default methods | Yes (Java 8+, C# 8+) | Yes |
| State | No fields | No fields (state belongs to the type) |
| Associated types | Limited / generics only | First-class (`type Item;`) |
| Associated constants | Static fields | `const ID: u32;` |
| Static dispatch | JIT may devirtualize | Guaranteed monomorphization with generics |
| Dynamic dispatch | Always (virtual) | Only when you write `dyn Trait` |
| Return `Self` / generic methods | Awkward | Natural (but affects `dyn` compatibility) |
| Retroactive implementation | No | **Yes** (extension traits) |

**Mental model:** A trait is **a set of capabilities a type can prove it has**, not a parent type. There's no "is-a" in the type hierarchy; instead there are *bounds*: "give me anything that can do X".

```
          ┌──────────── Trait `Shape` ─────────────┐
          │  fn area(&self) -> f64                 │
          │  fn name(&self) -> String  (default)   │
          └───────────────▲──────────▲─────────────┘
                          │          │
       impl Shape for     │          │   impl Shape for
          Circle ─────────┘          └───────── Square
        (separate block)               (separate block)

   Circle and Square have NO common ancestor type. They just both
   satisfy the contract.
```

### 5.3 Using traits: bounds

```rust
// Generic with bound (static dispatch)
fn print_area<T: Shape>(s: &T) { println!("{} = {}", s.name(), s.area()); }

// Equivalent sugar
fn print_area2(s: &impl Shape) { ... }

// Where clause for readability
fn total_area<I, S>(items: I) -> f64
where
    I: IntoIterator<Item = S>,
    S: Shape,
{
    items.into_iter().map(|s| s.area()).sum()
}

// Multiple bounds
fn debug_area<T: Shape + std::fmt::Debug>(s: &T) { println!("{s:?} {}", s.area()); }
```

Read `T: Shape` as **"T is any type that implements Shape"**. It's a *constraint on a type parameter*, not an inheritance relation.

### 5.4 Default methods & template-method style reuse

Default methods can call required methods, giving you the **Template Method** pattern without inheritance:

```rust
trait Report {
    fn title(&self) -> String;            // required
    fn body(&self) -> String;             // required
    fn render(&self) -> String {          // provided: uses the above
        format!("=== {} ===\n{}\n", self.title(), self.body())
    }
}
```

Implementors get `render` for free (and may override it). This is the trait-based replacement for "abstract class with a concrete method that calls abstract ones".

### 5.5 Associated types: "a type that goes with the trait"

```rust
trait Container {
    type Item;                                  // associated type
    fn get(&self, i: usize) -> Option<&Self::Item>;
    fn first(&self) -> Option<&Self::Item> { self.get(0) }
}

impl Container for Vec<String> {
    type Item = String;
    fn get(&self, i: usize) -> Option<&String> { <[String]>::get(self, i) }
}
```

**Associated type vs generic parameter**

```rust
trait Convert<T> { fn convert(&self) -> T; }    // generic: MANY impls per type possible
trait Iterator   { type Item; fn next(&mut self) -> Option<Self::Item>; } // ONE per type
```

- Use an **associated type** when for a given implementing type there is **exactly one** sensible choice (an iterator yields one `Item` type).
- Use a **generic parameter** when a type may implement the trait **multiple times** with different parameters (`From<i32>` and `From<&str>` for the same target).

### 5.6 Associated constants and generic traits

```rust
trait Animal {
    const LEGS: u32;
    fn name(&self) -> String;
    fn describe(&self) -> String { format!("{} has {} legs", self.name(), Self::LEGS) }
}
```

### 5.7 Supertraits: "trait inheritance" (requirements, not state)

```rust
trait Named { fn name(&self) -> String; }
trait Greeter: Named {                         // anyone implementing Greeter MUST implement Named
    fn greet(&self) -> String { format!("Hello, {}!", self.name()) }
}
```

`trait A: B` means *"A requires B"* (B is a supertrait). It is **requirement composition**, not implementation inheritance. A common idiom is `trait Plugin: Send + Sync + 'static`.

```
        Named  ◄──────  Greeter
     (requirement)    (requires Named)

   impl Greeter for T  ⟹  compiler demands  impl Named for T
```

### 5.8 Blanket implementations & extension traits

Implement a trait for **every** type satisfying some bound:

```rust
trait Describe { fn describe(&self) -> String; }

impl<T: std::fmt::Debug> Describe for T {          // blanket impl
    fn describe(&self) -> String { format!("<<{:?}>>", self) }
}
// Now 5.describe(), "x".describe(), vec![1].describe() all work.
```

The standard library does this constantly: `impl<T: Display> ToString for T`, `impl<T, U: From<T>> Into<U> for T`.

**Extension traits** add methods to foreign types:

```rust
trait StrExt { fn shout(&self) -> String; }
impl StrExt for str { fn shout(&self) -> String { self.to_uppercase() + "!" } }
"hi".shout();   // "HI!" (when StrExt is in scope)
```

(C# extension methods, Kotlin extension functions, Swift protocol extensions — Rust has the trait-based version.)

### 5.9 Coherence and the orphan rule

You may implement trait `Tr` for type `Ty` only if **either** `Tr` **or** `Ty` is defined in *your* crate.

```
          Trait is local?   Type is local?   Allowed?
              yes               yes             ✔
              yes               no              ✔  (your trait on i32)
              no                yes             ✔  (Display for your struct)
              no                no              ✘  (Display for Vec<u8>) ← ORPHAN
```

Why: guarantees that two crates can't provide conflicting impls, so there's always **at most one implementation** of `Trait for Type`. Workaround: the **newtype pattern** (`struct MyVec(Vec<u8>); impl Display for MyVec`).

### 5.10 The traits you must know (the "built-in interfaces")

| Trait | Role | OOP analog |
|---|---|---|
| `Debug` / `Display` | Developer / user formatting | `toString` |
| `Clone` / `Copy` | Duplicate | `clone`, value semantics |
| `Drop` | Cleanup | destructor / `IDisposable.Dispose` |
| `Default` | Default value | default ctor |
| `PartialEq`/`Eq`, `PartialOrd`/`Ord`, `Hash` | Equality, ordering, hashing | `equals`, `Comparable`, `hashCode` |
| `From`/`Into`, `TryFrom`/`TryInto`, `AsRef`/`AsMut` | Conversion | casts / converting ctors |
| `Iterator` / `IntoIterator` | Iteration | `Iterable`/`Iterator`, `IEnumerable` |
| `Deref`/`DerefMut` | Smart-pointer dereference | operator `*`, `->` |
| `Add`, `Sub`, `Mul`, `Index`, `Neg`, ... | Operator overloading | operator overloading |
| `Fn`, `FnMut`, `FnOnce` | Callable things (closures) | functional interfaces / delegates |
| `Send` / `Sync` | Thread-safety markers | none (compiler-checked!) |
| `Sized` | Known size at compile time | none |
| `Error` | Error types | `Exception` |
| `Any` | Runtime type identity | `Object`/reflection |
| `Borrow`/`ToOwned` | Borrowed↔owned views | — |
| `Future` | Async computation | `Promise`/`Task` |

#### Marker traits: capabilities with no methods

`Send` ("safe to move to another thread") and `Sync` ("safe to share `&T` across threads") are **auto traits**: the compiler derives them structurally. This is how Rust prevents data races *at compile time*. There is no OOP equivalent; it's a game changer for concurrency design.

### 5.11 Operator overloading through traits

```rust
use std::ops::Add;

#[derive(Debug, Clone, Copy, PartialEq)]
struct V2 { x: f64, y: f64 }

impl Add for V2 {
    type Output = V2;
    fn add(self, o: V2) -> V2 { V2 { x: self.x + o.x, y: self.y + o.y } }
}
let v = V2 { x: 1.0, y: 2.0 } + V2 { x: 3.0, y: 4.0 };
```

### 5.12 Traits with closures: `Fn`, `FnMut`, `FnOnce`

A single-method interface ("functional interface") is just a closure in Rust:

```rust
fn apply<F: Fn(i32) -> i32>(f: F, x: i32) -> i32 { f(x) }
apply(|n| n * 2, 21);
```

| Trait | Closure can... | Callable |
|---|---|---|
| `FnOnce` | consume captured values | once |
| `FnMut`  | mutate captured values | many times, needs `&mut` |
| `Fn`     | only read captured values | many times, shared |

Hierarchy: `Fn ⊂ FnMut ⊂ FnOnce` (every `Fn` is also `FnMut` and `FnOnce`). Many "Strategy"/"Command"/"Callback" patterns collapse to a closure parameter.

### 5.13 Async functions in traits and `impl Trait` in traits

Modern Rust allows `async fn` and return-position `impl Trait` directly in traits (stable since 1.75):

```rust
trait Repo {
    async fn find(&self, id: u64) -> Option<User>;          // ok for generics
    fn ids(&self) -> impl Iterator<Item = u64>;             // RPITIT
}
```

Caveat: traits using these are **not usable as `dyn Trait`** directly (the returned type is anonymous/unsized). For `dyn`, use the `async_trait` crate or return `Pin<Box<dyn Future<...> + Send + '_>>` by hand.

---

## 6. Encapsulation → Modules, `pub` and Privacy

### 6.1 The fundamental difference: privacy is **module-based**

In Java/C++/C#, `private` means "only this *class*". In Rust, items (fields, functions, types) are **private to the module where they're defined (and its descendants)**. A module is the unit of encapsulation.

```
 crate (root)
 ├── mod bank                    ◄── encapsulation boundary
 │    ├── struct Account { balance }        (field private to `bank` + children)
 │    ├── impl Account { fn audit() }       (private fn, sees `balance`)
 │    └── mod internal { ... }              (child: CAN see parent's private items)
 └── main.rs / other modules      ◄── CANNOT see `Account.balance` or `audit`
```

Rule: **a private item is visible in the module where it's defined and in all descendants of that module.** Children can see up; siblings and parents *can't* see into children's private items.

### 6.2 Visibility levels

| Syntax | Visible to |
|---|---|
| *(nothing)* | Current module and its descendants |
| `pub(self)` | Same as nothing (explicit) |
| `pub(super)` | Parent module (and its descendants) |
| `pub(crate)` | Whole crate, not external users |
| `pub(in path::to::mod)` | A specific ancestor module |
| `pub` | Everyone who can reach the path (to outside crates, if the whole path is `pub`) |

This is closer to Java's package-private + public, but more granular. There is **no `protected`** because there is no inheritance of fields.

Visibility applies to: modules, structs, **each field individually**, enum (variants are *always* as public as the enum), functions/methods, constants, traits, type aliases, `use` re-exports.

```rust
pub mod bank {
    pub struct Account {
        pub owner: String,        // anyone can read/write
        balance: i64,             // private to `bank`
        pub(crate) id: u64,       // visible inside this crate only
    }
    impl Account {
        pub fn new(owner: &str, id: u64) -> Self { Self { owner: owner.into(), balance: 0, id } }
        pub fn balance(&self) -> i64 { self.balance }
    }
}

// elsewhere:
let a = bank::Account::new("Ada", 1);
// a.balance = 5;          // ERROR: field `balance` is private
// bank::Account { owner: "x".into(), balance: 0, id: 3 }  // ERROR: can't construct, private field
```

**Important consequence:** a struct with *any* private field **cannot be constructed with a literal outside its module**, forcing callers through your constructor → invariants enforced.

### 6.3 Encapsulation to protect **invariants**

The purpose is not secrecy; it's **making it impossible to break an invariant from outside**.

```rust
pub struct Percentage(u8);                  // private field

impl Percentage {
    pub fn new(v: u8) -> Option<Self> { (v <= 100).then(|| Self(v)) }
    pub fn get(self) -> u8 { self.0 }
}
// Any `Percentage` anywhere in the program is guaranteed 0..=100.
```

Design recipe:
1. Keep fields private.
2. Provide constructors that **validate** (return `Result`/`Option`).
3. Provide methods that **preserve** the invariant.
4. Expose read access via methods (or `pub` for fields that have *no* invariants).

### 6.4 Getters and setters: do you need them?

Rust culture: **don't write trivial getters/setters by reflex.**

- If a field has no invariant, make it `pub`. (`Point { pub x, pub y }` is fine.)
- If it has an invariant, expose a method that **does something meaningful** (`deposit`, `withdraw`) rather than `set_balance`.
- Getter naming: `fn name(&self) -> &str` (no `get_` prefix; the std convention). Setter: `fn set_name(&mut self, ...)` when needed.
- Return **borrowed** views (`&str`, `&[T]`) not clones, when possible.

### 6.5 Controlling the public API surface

```rust
// lib.rs
mod parser;            // private module (implementation detail)
mod lexer;
pub use parser::{parse, ParseError};   // re-export: the *public* path is `crate::parse`
```

Module privacy + `pub use` lets you **flatten and curate** your API independent of file layout.

### 6.6 Hiding implementation types: opaque returns

```rust
pub fn evens() -> impl Iterator<Item = u32> {    // caller can't name the concrete type
    (0..).step_by(2)
}
```
Callers only know "some iterator of u32". You can change the internals later without breaking them.

### 6.7 Sealed traits (preventing external implementation)

Equivalent of a `final`/closed interface:

```rust
mod private { pub trait Sealed {} }
pub trait Backend: private::Sealed { fn run(&self); }

pub struct Fast; impl private::Sealed for Fast {} impl Backend for Fast { fn run(&self) {} }
// External crates can use `Backend` but can't implement it (they can't name `Sealed`).
```

### 6.8 Forward-compat: `#[non_exhaustive]`

```rust
#[non_exhaustive] pub enum Error { NotFound, Denied }   // downstream `match` needs a `_` arm
#[non_exhaustive] pub struct Options { pub verbose: bool }   // can't be built by literal outside crate
```
Lets you add variants/fields without a breaking change.

### 6.9 Encapsulation vs *unsafe*

Rust's strongest encapsulation story: **`unsafe` code is encapsulated behind safe APIs**. A module can use `unsafe` internally and uphold invariants with private fields; the compiler guarantees outside users can't violate them. `Vec`, `Rc`, `Mutex` are built this way. The privacy boundary *is* the soundness boundary.

```
 ┌────────────────────── module (safety boundary) ──────────────────────┐
 │  private fields (ptr, len, cap)   unsafe { raw pointer ops }         │
 │            ▲ invariants: len <= cap, ptr valid for cap items         │
 │            │ maintained ONLY by this module's code                   │
 └────────────┼─────────────────────────────────────────────────────────┘
              │ pub fn push / pop / get   (safe API)
              ▼
        outside world: can't cause UB no matter what it calls
```

### 6.10 Interior mutability: when "immutable" things must mutate

`&self` normally forbids mutation. Types like `Cell`, `RefCell`, `Mutex`, `RwLock`, `Atomic*`, `OnceCell` move the borrow check or synchronization to runtime/hardware:

| Type | Threads | Checking | Use |
|---|---|---|---|
| `Cell<T>` | single | none (copy in/out) | tiny `Copy` flags/counters |
| `RefCell<T>` | single | **runtime** borrow check (panics on violation) | graph/tree sharing with `Rc` |
| `Mutex<T>` / `RwLock<T>` | multi | locking | shared state across threads |
| `Atomic*` | multi | lock-free | counters, flags |
| `OnceCell` / `OnceLock` | single / multi | set-once | lazy init, globals |

This is how a method taking `&self` (a "logically const" method in C++ terms, e.g. a cache) can still update hidden state — the encapsulated version of C++ `mutable`.

---

## 7. Polymorphism → Generics (static) and `dyn` (dynamic)

OOP typically has one kind of polymorphism (subtype/virtual). Rust offers a **menu**:

| Kind | Rust tool | Decided at | Cost | Heterogeneous collection? |
|---|---|---|---|---|
| **Parametric** | Generics `<T>` | compile time | zero (monomorphized) | No |
| **Ad-hoc** (bounded) | Trait bounds `<T: Trait>` / `impl Trait` | compile time | zero | No (one concrete type per instantiation) |
| **Subtype/dynamic** | `dyn Trait` | runtime | vtable call + pointer | **Yes** |
| **Closed set** | `enum` + `match` | compile time | tag check | Yes |
| **Functional** | Closures, `fn` pointers, `dyn Fn` | either | depends | Yes (as `Box<dyn Fn>`) |

### 7.1 Static dispatch: generics & monomorphization

```rust
fn render<T: Shape>(s: &T) -> String { format!("{}", s.area()) }

render(&Circle { r: 1.0 });
render(&Square { s: 2.0 });
```

The compiler generates **a specialized copy per concrete type** used:

```
 SOURCE                              COMPILED (conceptually)
 ───────                             ──────────────────────────────────────
 fn render<T: Shape>(s:&T)   ──►     fn render_Circle(s:&Circle) { Circle::area(s) ... }
                                     fn render_Square(s:&Square) { Square::area(s) ... }

 Call sites are DIRECT calls  ➜  inlinable ➜ optimizable ➜ zero overhead.
 Tradeoff: bigger binary (code bloat), longer compile time.
```

### 7.2 `impl Trait` in argument and return position

```rust
fn show(x: impl Display) { println!("{x}") }          // sugar for generics
fn make() -> impl Fn(i32) -> i32 { |n| n + 1 }         // returns ONE concrete (hidden) type
```

**Limitation:** `-> impl Trait` returns *one* concrete type; you can't return a Circle in one branch and Square in another. For that you need `dyn` (or an enum).

### 7.3 Dynamic dispatch: trait objects

```rust
let shapes: Vec<Box<dyn Shape>> = vec![
    Box::new(Circle { r: 1.0 }),
    Box::new(Square { s: 2.0 }),
];
for s in &shapes { println!("{} {}", s.name(), s.area()); }   // chosen at runtime
```

`dyn Shape` is an **unsized type** (size unknown), so you always use it behind a pointer: `&dyn Shape`, `&mut dyn Shape`, `Box<dyn Shape>`, `Rc<dyn Shape>`, `Arc<dyn Shape>`.

### 7.4 What a trait object really is: the fat pointer and vtable

This is the *actual* mechanism, and it's what you need in your head:

```
   Box<dyn Shape>  /  &dyn Shape   =   FAT POINTER (2 machine words = 16 bytes on 64-bit)

   ┌─────────────────┬─────────────────┐
   │  data pointer   │ vtable pointer  │
   └────────┬────────┴────────┬────────┘
            │                 │
            ▼                 ▼
   ┌──────────────────┐   ┌─────────────────────────────────┐   (one vtable per
   │ concrete value   │   │ VTABLE for  (Circle as Shape)   │    (Type, Trait) pair,
   │ e.g. Circle{r:1} │   ├─────────────────────────────────┤    static, in read-only
   │ (on heap for Box)│   │ drop_in_place::<Circle>         │    memory)
   └──────────────────┘   │ size_of::<Circle>()             │
                          │ align_of::<Circle>()            │
                          │ <Circle as Shape>::area         │ ──► machine code
                          │ <Circle as Shape>::name         │ ──► machine code
                          └─────────────────────────────────┘

   Call:  s.area()   ⟹   load fn ptr from vtable[slot_of_area]; call it(data_ptr)
```

Compare with C++: there the **vptr lives inside every object** (so every instance of a polymorphic class pays 8 bytes, even when used statically). In Rust the vtable pointer lives **in the reference**, so `Circle` itself stays vtable-free, and you only "pay" when you make a `dyn`.

```
  C++ polymorphic object                 Rust
  ┌────────┬──────────────┐              Circle (plain):  ┌───────────┐
  │ vptr ──┼─► vtable     │                               │ r: f64    │   (8 bytes)
  │ fields │              │                               └───────────┘
  └────────┴──────────────┘              &dyn Shape:  [ ptr → Circle | ptr → vtable ] (16 bytes)
```

### 7.5 Generics vs `dyn`: how to choose

| | Generics / `impl Trait` | `dyn Trait` |
|---|---|---|
| Dispatch | static, inlinable | dynamic (indirect call; no inlining across it) |
| Binary size | grows per type | one copy of code |
| Compile time | slower | faster |
| Heterogeneous `Vec` | ✘ | ✔ |
| Runtime type chosen by config/plugins | ✘ | ✔ |
| Return different types from one function | ✘ (use enum) | ✔ |
| Needs heap/indirection | no | yes (pointer) |
| Trait features allowed | all | only "dyn-compatible" traits |
| Method with generic params | ✔ | ✘ (unless `where Self: Sized`) |

**Rule of thumb:**
- Default to **generics** (fast, simple types, compiler can optimize).
- Use **`dyn`** when you need a *collection of different concrete types*, *runtime selection* (plugins, config), *to cut compile times/binary size*, or *to hide types at API boundaries*.
- Use **`enum`** when the possibilities are a **closed** known set — you get static dispatch **and** heterogeneity, with no heap.

### 7.6 Dyn compatibility (formerly "object safety")

Not every trait can be a `dyn Trait`. The compiler must build a vtable, so a trait is **dyn compatible** only if (simplified):

1. No `Self: Sized` requirement on the trait itself.
2. Methods don't return `Self` (unknown size) — unless `where Self: Sized`.
3. Methods have **no generic type parameters** (infinite vtable) — unless `where Self: Sized`.
4. No associated functions without a receiver — unless `where Self: Sized`.
5. No associated consts.
6. Supertraits must also be dyn compatible (but `Self: Sized` supertrait breaks it).
7. Methods using `async fn`/`-> impl Trait` aren't (directly) dyn compatible.

```rust
trait Cloneish { fn dup(&self) -> Self; }          // ✘ returns Self → NOT dyn compatible
trait Ok1 {
    fn name(&self) -> String;                       // ✔
    fn dup(&self) -> Self where Self: Sized;        // ✔ excluded from vtable
    fn map<F: Fn()>(&self, f: F) where Self: Sized; // ✔ excluded from vtable
}
```

Workaround for "clone a `Box<dyn Trait>`": add `fn box_clone(&self) -> Box<dyn Trait>` to the trait.

### 7.7 Trait objects: lifetimes, `Send`, `Sync` and pointer choice

```rust
Box<dyn Shape>                  // = Box<dyn Shape + 'static>   (owned; no borrowed data inside)
&'a dyn Shape                   // = &'a (dyn Shape + 'a)
Box<dyn Shape + Send>           // can move between threads
Arc<dyn Shape + Send + Sync>    // shareable across threads
Box<dyn Fn(i32) -> i32 + Send + 'static>   // typical callback type
```

| Pointer | Ownership | Use |
|---|---|---|
| `&dyn T` / `&mut dyn T` | borrowed | temporary polymorphic argument |
| `Box<dyn T>` | single owner | owned heterogeneous collection |
| `Rc<dyn T>` | shared, single-thread | shared plugins in one thread |
| `Arc<dyn T>` | shared, multi-thread | shared services across threads |

### 7.8 Trait upcasting and downcasting

**Upcasting** (`&dyn Sub` → `&dyn Super`) is stable since Rust 1.86:

```rust
trait Animal { fn name(&self) -> String; }
trait Dog: Animal { fn fetch(&self); }
fn f(d: &dyn Dog) { let a: &dyn Animal = d; println!("{}", a.name()); }
```

**Downcasting** (`dyn Trait` → concrete type) is the escape hatch, via `Any`:

```rust
use std::any::Any;
trait Component: Any { fn as_any(&self) -> &dyn Any; }
impl Component for Health { fn as_any(&self) -> &dyn Any { self } }

if let Some(h) = comp.as_any().downcast_ref::<Health>() { /* it's Health */ }
```
If you downcast a lot, your design probably wants an `enum` instead.

### 7.9 Enum dispatch: heterogeneity without the heap

```rust
enum AnyShape { Circle(Circle), Square(Square) }

impl Shape for AnyShape {
    fn area(&self) -> f64 {
        match self { AnyShape::Circle(c) => c.area(), AnyShape::Square(s) => s.area() }
    }
}
let v: Vec<AnyShape> = vec![...];     // contiguous, cache-friendly, no vtable, no Box
```

```
 Vec<Box<dyn Shape>>                    Vec<AnyShape>
 ┌────┬────┬────┐                       ┌──────────┬──────────┬──────────┐
 │fat │fat │fat │  pointers             │tag+Circle│tag+Square│tag+Circle│  inline data
 └─┬──┴─┬──┴─┬──┘                       └──────────┴──────────┴──────────┘
   ▼    ▼    ▼   scattered heap objects   contiguous, one allocation
```
(The `enum_dispatch` crate automates writing that `impl`.)

### 7.10 Putting it together: one problem, four implementations

Problem: *"A list of shapes, sum the areas."*

```rust
// (A) Generics: all same type
fn sum_a<S: Shape>(v: &[S]) -> f64 { v.iter().map(Shape::area).sum() }

// (B) dyn: mixed types, open set
fn sum_b(v: &[Box<dyn Shape>]) -> f64 { v.iter().map(|s| s.area()).sum() }

// (C) enum: mixed types, closed set
fn sum_c(v: &[AnyShape]) -> f64 { v.iter().map(|s| s.area()).sum() }

// (D) closures: just "things that compute an area"
fn sum_d(v: &[Box<dyn Fn() -> f64>]) -> f64 { v.iter().map(|f| f()).sum() }
```

### 7.11 Associated types vs generics vs `dyn` in trait design (quick guide)

```
 Do implementors choose ONE related type?     → associated type   (Iterator::Item)
 Can one type implement it for MANY params?   → generic trait     (From<T>)
 Need runtime heterogeneity?                  → dyn Trait
 Need to name a type inside the trait?        → associated type or generic method
```

---

## 8. Inheritance → Composition + Traits

### 8.1 There is no implementation inheritance

A `struct` cannot extend another `struct`. This is deliberate. Inheritance in OOP bundles three separable things:

```
   OOP `extends` =  ┌────────────────────────────┐   Rust replacement
                    │ 1. Subtyping (is-a)        │ → traits + generics / dyn
                    │ 2. Code reuse              │ → composition, default methods, generics
                    │ 3. Field/layout sharing    │ → embed a struct as a field
                    └────────────────────────────┘
```

Problems with inheritance Rust sidesteps: fragile base class, the diamond problem, tight coupling, exposing internals via `protected`, Liskov violations, and deep hierarchies that are hard to reason about.

### 8.2 Reuse by composition (embedding)

```rust
struct Engine { hp: u32 }
impl Engine { fn start(&mut self) { /* ... */ } }

struct Car {
    engine: Engine,        // "has-a" instead of "is-a"
    model: String,
}
impl Car {
    fn start(&mut self) { self.engine.start(); }   // explicit delegation
}
```

Memory: the `Engine` lives *inline* inside `Car` (no pointer), just like a C++ member, cheaper than a Java reference.

```
 Car (one contiguous block)
 ┌──────────────────────────────┐
 │ engine: Engine { hp }        │  ◄── embedded inline
 │ model:  String { ptr,cap,len}│
 └──────────────────────────────┘
```

The cost is **boilerplate delegation**. Mitigations: crates like `delegate` / `ambassador`, or sensible API design (expose the component: `car.engine()` returning `&Engine`), or trait implementations that forward.

### 8.3 Reuse + polymorphism: composition *and* traits

The standard replacement for "abstract base class with shared state + abstract methods":

```java
// Java
abstract class Animal {
    protected String name;
    Animal(String n) { name = n; }
    void introduce() { System.out.println("I'm " + name + ", I say " + sound()); }
    abstract String sound();
}
class Dog extends Animal { String sound() { return "woof"; } }
```

```rust
// Rust
trait Animal {
    fn name(&self) -> &str;             // access instead of field inheritance
    fn sound(&self) -> String;
    fn introduce(&self) -> String {     // shared behavior = default method
        format!("I'm {}, I say {}", self.name(), self.sound())
    }
}

struct Dog { name: String }
impl Animal for Dog {
    fn name(&self) -> &str { &self.name }
    fn sound(&self) -> String { "woof".into() }
}
```

When several implementors share **state/logic** (not just behavior), extract it into a **component struct** and embed it:

```rust
struct Base { name: String, age: u32 }          // shared state & logic
impl Base { fn describe(&self) -> String { format!("{} ({})", self.name, self.age) } }

struct Dog { base: Base, breed: String }
struct Cat { base: Base, indoor: bool }
// Both reuse Base by containing it; both implement `Animal` via base.name.
```

### 8.4 Delegation through traits (the "decorator/wrapper" pattern)

Because a generic wrapper can implement the same trait as what it wraps, you get **layered behavior** with static dispatch:

```rust
trait Logger { fn log(&self, msg: &str); }

struct ConsoleLogger;
impl Logger for ConsoleLogger { fn log(&self, m: &str) { println!("{m}") } }

struct Timestamped<L: Logger> { inner: L }
impl<L: Logger> Logger for Timestamped<L> {
    fn log(&self, m: &str) { self.inner.log(&format!("[{}] {m}", now())); }
}
// Stack decorators: Timestamped<Prefixed<ConsoleLogger>> — resolved at compile time.
```

This is exactly what iterator adapters do: `iter.map(..).filter(..).take(..)` produces `Take<Filter<Map<I, F>, P>>`, all statically dispatched and inlined.

### 8.5 Composing traits: supertraits, bounds, blanket impls

```
 OOP deep hierarchy:                       Rust: small orthogonal traits combined at use site
      Animal                                    trait Named   trait Walk   trait Swim   trait Fly
       └ Bird                                       \           |           |            /
          └ FlyingBird                       fn go<T: Named + Walk + Fly>(t: &T)
             └ Duck                          struct Duck;  impl Named+Walk+Swim+Fly for Duck
```

You assemble capabilities à la carte. A `Duck` is "walkable, swimmable, flyable"; a `Penguin` is "walkable, swimmable" — no awkward `Bird.fly()` that throws "not supported".

Blanket impl as "free inheritance of behavior":

```rust
trait Walk { fn walk(&self); }
trait Run: Walk { fn run(&self) { for _ in 0..3 { self.walk(); } } }   // default built on Walk
impl<T: Walk> Run for T {}       // everything that Walks also Runs
```

### 8.6 Solving the diamond problem: explicit disambiguation

If two traits define the same method name for a type, Rust makes you say which:

```rust
trait Pilot  { fn fly(&self); }
trait Wizard { fn fly(&self); }
struct Human;
impl Pilot  for Human { fn fly(&self) { println!("captain speaking") } }
impl Wizard for Human { fn fly(&self) { println!("up!") } }
impl Human            { fn fly(&self) { println!("*waves arms*") } }

let h = Human;
h.fly();                 // inherent method wins: *waves arms*
Pilot::fly(&h);          // explicit trait
<Human as Wizard>::fly(&h);   // fully-qualified syntax
```

No ambiguity, no hidden "which parent wins" resolution order (cf. C++ MRO / Python C3).

### 8.7 `Deref` is not inheritance (common trap)

`Deref` lets `Wrapper` auto-forward method calls to its inner value (`String` → `str`, `Box<T>` → `T`). It looks like inheritance, and people abuse it for that. **Don't.** `Deref` is for **smart pointers**. Using it to fake "subclass gets parent's methods" produces confusing APIs (methods leak, trait bounds don't follow, no subtyping). Prefer explicit delegation, or a trait.

### 8.8 When you genuinely want an "is-a" hierarchy

| Need | Rust answer |
|---|---|
| Closed hierarchy (AST, protocol, states) | `enum` with variants; shared behavior as `impl Enum` methods |
| Open hierarchy w/ shared API | `trait` + `dyn Trait`; shared state in embedded component |
| Specialization of generic behavior | Blanket impls + trait bounds (note: *specialization* itself is unstable) |
| "Abstract class + template method" | Trait with default methods |
| "Mixin" | Trait with default methods / extension trait |
| "Protected members" | `pub(crate)` / `pub(super)` or restructure modules |
| `super.method()` call | Call the component directly (`self.base.method()`) or `Trait::method(&self.inner)` |
| Entity systems (games, simulation) | Composition-heavy: ECS (data in components, behavior in systems) |

### 8.9 Why composition-first designs fit Rust's borrow checker

Inheritance-style object graphs (child ↔ parent pointers, shared mutable base state) fight ownership. Composition forms a **tree of ownership**, which is exactly what the borrow checker models:

```
 OWNERSHIP TREE (Rust-friendly)             OBJECT GRAPH (GC-friendly, borrow-checker-hostile)

        App                                       ┌────► Window ◄────┐
       ┌─┴─────┐                                  │         │        │
     Db      Cache                              Button ◄──► Panel ──►│
      │         │                                  └──────► Label ───┘
   Pool      Entries                              (cycles, back-pointers)
```

When you truly need graphs: `Rc<RefCell<T>>` + `Weak<T>` for back-edges, **or** indices into a `Vec` (arena/ID-based design), which is usually better.

---

## 9. Things OOP Programmers Reach For (and the Rust Answer)

### 9.1 `null` → `Option<T>`

```rust
fn find_user(id: u64) -> Option<User> { ... }

match find_user(7) {
    Some(u) => println!("{}", u.name),
    None    => println!("no such user"),
}
let name = find_user(7).map(|u| u.name).unwrap_or_default();
let n = find_user(7)?.name;            // `?` early-returns None from an Option-returning fn
```
You *cannot forget* the null check; the type forces it. `Option<&T>`/`Option<Box<T>>` cost nothing extra (niche optimization).

### 9.2 Exceptions → `Result<T, E>` and `?`

```rust
use std::{fs, io};

fn read_config(p: &str) -> Result<Config, ConfigError> {
    let text = fs::read_to_string(p)?;        // io::Error auto-converted via From
    let cfg  = parse(&text)?;                 // ParseError auto-converted via From
    Ok(cfg)
}

#[derive(Debug)]
enum ConfigError { Io(io::Error), Parse(ParseError) }
impl From<io::Error>   for ConfigError { fn from(e: io::Error)   -> Self { Self::Io(e) } }
impl From<ParseError>  for ConfigError { fn from(e: ParseError)  -> Self { Self::Parse(e) } }
```

```
  Exceptions (hidden control flow)         Result (visible in signature)
  ─────────────────────────────           ─────────────────────────────
  void f() throws IOException             fn f() -> Result<(), io::Error>
  callers may forget to catch             callers MUST handle or propagate (#[must_use])
  stack unwinding by default              plain return values, zero-cost on happy path
```

`panic!` exists for **bugs** (index out of bounds, broken invariants, `unwrap()` on `None`), not for expected failures. Libraries: `thiserror` (define error enums), `anyhow` (application-level "any error").

### 9.3 Garbage collection → Ownership + RAII + (optionally) reference counting

| Situation | Tool |
|---|---|
| One owner | Plain value / `Box<T>` |
| Many readers, single thread | `Rc<T>` |
| Many readers, multi-thread | `Arc<T>` |
| Shared **and** mutable, single thread | `Rc<RefCell<T>>` |
| Shared **and** mutable, multi-thread | `Arc<Mutex<T>>` / `Arc<RwLock<T>>` |
| Parent pointers / cycles | `Weak<T>` for the back-edge |
| Avoid pointers entirely | indices/IDs into a `Vec` or slotmap |

```
  Rc<RefCell<Node>> structure

  Rc handle A ──┐
                ├──►┌───────────────────────────────┐
  Rc handle B ──┘   │ strong_count = 2              │
                    │ weak_count   = 0              │
                    │ RefCell { borrow_flag, Node } │
                    └───────────────────────────────┘
  drop(A) → strong=1;  drop(B) → strong=0 → Node dropped, memory freed.
```

Deterministic, no GC pauses, no finalizer ordering puzzles. Reference cycles leak (like in refcounted systems), hence `Weak`.

### 9.4 Method overloading → distinct names, traits, generics

```rust
// OOP: print(int), print(String), print(double)
// Rust option 1: generic with bound
fn print<T: std::fmt::Display>(x: T) { println!("{x}") }
// option 2: different names (clearer)
fn from_str(s: &str) -> Self; fn from_bytes(b: &[u8]) -> Self;
// option 3: accept many forms via Into / AsRef
fn open(path: impl AsRef<std::path::Path>) { ... }  // accepts &str, String, PathBuf
fn greet(name: impl Into<String>) { ... }
```

### 9.5 Default/named arguments → builder, `Default`, struct update, `Option`

See §4.5. A `Config { ..Default::default() }` or a builder is the idiom.

### 9.6 Static members & singletons

```rust
use std::sync::{OnceLock, LazyLock, Mutex, atomic::{AtomicUsize, Ordering}};

static COUNTER: AtomicUsize = AtomicUsize::new(0);                       // global counter
static CONFIG: OnceLock<Config> = OnceLock::new();                        // set once
static CACHE:  LazyLock<Mutex<HashMap<String, String>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));                         // lazy global
```
Strong advice: **prefer passing dependencies explicitly** (as parameters/fields). Globals make testing hard and hide data flow.

### 9.7 Generics: Java erasure / C++ templates → bounded monomorphized generics

- Like C++ templates: monomorphized, zero-cost.
- Unlike C++ templates: **bounds are checked at the definition**, not at instantiation → readable errors, no SFINAE-style hacks.
- Unlike Java: **no type erasure**; `Vec<u8>` is a real distinct type with a real layout; can be primitives with no boxing.
- **Const generics**: `struct Matrix<const R: usize, const C: usize>`.
- **Lifetimes** are also generic parameters (`struct View<'a> { s: &'a str }`).

### 9.8 Lifetimes: the part with no OOP analog

A reference can't outlive what it points to. Usually the compiler infers; when a struct *holds* a reference it must say so:

```rust
struct Parser<'a> { input: &'a str, pos: usize }   // Parser can't outlive the string it borrows
impl<'a> Parser<'a> {
    fn new(input: &'a str) -> Self { Self { input, pos: 0 } }
    fn next_word(&mut self) -> Option<&'a str> { /* returns slice of the original input */ None }
}
```

Mental model: **a lifetime is a label for "how long this borrow is valid"**; the compiler proves no dangling reference exists. In design terms: **prefer owned data in long-lived structs** (`String`, `Vec`); use borrowed fields (`&'a str`) for short-lived views/parsers/iterators.

### 9.9 Reflection / annotations → derive & macros

Compile-time code generation replaces runtime reflection:
- `#[derive(Serialize, Deserialize)]` (serde)
- `macro_rules!` for pattern macros; procedural macros for custom derive/attributes
No runtime reflection by default (`Any` offers only type-id checks).

### 9.10 Inner classes / nested types → modules & closures

Nest by **module**, not by class. Anonymous inner classes/lambdas → closures (they capture environment by ref, mut ref, or move).

### 9.11 Interfaces for testing (mocking)

Define a trait at the boundary, implement it for the real thing and a fake:

```rust
trait Clock { fn now(&self) -> u64; }
struct SystemClock; impl Clock for SystemClock { fn now(&self) -> u64 { /* real */ 0 } }
struct FixedClock(u64); impl Clock for FixedClock { fn now(&self) -> u64 { self.0 } }

struct Service<C: Clock> { clock: C }       // DI via generics (zero cost)
// or: struct Service { clock: Box<dyn Clock> }  // DI via dyn (flexible)
```
Crates like `mockall` auto-generate mocks.

### 9.12 Concurrency: OOP "thread-safe class" → compiler-checked `Send`/`Sync`

```rust
use std::{sync::{Arc, Mutex}, thread};
let counter = Arc::new(Mutex::new(0));
let hs: Vec<_> = (0..4).map(|_| {
    let c = Arc::clone(&counter);
    thread::spawn(move || { *c.lock().unwrap() += 1; })
}).collect();
for h in hs { h.join().unwrap(); }
```
`Rc<T>` is `!Send`: if you try to send it to a thread, **compile error**. Data races cannot compile.

---

## 10. Design Patterns in Rust

How classic GoF patterns look when you stop using inheritance.

| Pattern | OOP implementation | Idiomatic Rust |
|---|---|---|
| **Strategy** | interface + implementations | generic `T: Trait`, `Box<dyn Trait>`, or just a closure `F: Fn(...)` |
| **Observer** | listener interface + list | `Vec<Box<dyn FnMut(&Event)>>`, or channels (`mpsc`), or `Weak<RefCell<..>>` |
| **State** | state objects + context | `enum` state (+ `match`), or **typestate** (generic over state marker) |
| **Visitor** | double dispatch | `enum` + `match`; or a `Visitor` trait for foreign trees |
| **Builder** | fluent mutable builder | consuming builder (`mut self -> Self`) |
| **Factory** | creator methods / abstract factory | associated fns, `From`, functions returning `Box<dyn Trait>` or `enum` |
| **Decorator** | wrapper class | generic wrapper implementing same trait |
| **Adapter** | wrapper class | newtype + trait impl; `From`/`Into` |
| **Command** | command objects with `execute()` | `enum Command` or `Box<dyn FnOnce()>` |
| **Iterator** | iterator class | `impl Iterator for X` (built-in) |
| **Singleton** | static instance | `OnceLock`/`LazyLock`, or pass `&Context` |
| **Template method** | abstract class | trait default methods |
| **Composite** | component interface + tree | `enum Node { Leaf(..), Branch(Vec<Node>) }` |
| **Proxy** | same-interface wrapper | wrapper type implementing the trait; `Deref` for smart pointers |
| **Prototype** | `clone()` | `#[derive(Clone)]` |
| **Chain of responsibility** | linked handlers | `Vec<Box<dyn Handler>>` + iterate; or iterator `find_map` |

### 10.1 Strategy: three styles

```rust
// (1) generics
struct Sorter<S: Fn(&i32, &i32) -> std::cmp::Ordering> { cmp: S }
// (2) trait + dyn (swap at runtime)
trait Pricing { fn price(&self, base: f64) -> f64; }
struct Checkout { pricing: Box<dyn Pricing> }
// (3) just a function pointer
struct Checkout2 { pricing: fn(f64) -> f64 }
```

### 10.2 State pattern: enum vs typestate

**Enum (runtime state, flexible):**

```rust
enum Order { Draft(Items), Paid { items: Items, receipt: Receipt }, Shipped(Tracking) }

impl Order {
    fn pay(self, r: Receipt) -> Result<Order, (Order, Error)> {
        match self {
            Order::Draft(items) => Ok(Order::Paid { items, receipt: r }),
            other => Err((other, Error::InvalidState)),
        }
    }
}
```

**Typestate (compile-time state, illegal transitions don't compile):**

```rust
use std::marker::PhantomData;

struct Draft; struct Paid; struct Shipped;                    // zero-sized state markers
struct Order<S> { items: Vec<Item>, _s: PhantomData<S> }

impl Order<Draft> {
    fn new() -> Self { Order { items: vec![], _s: PhantomData } }
    fn pay(self) -> Order<Paid> { Order { items: self.items, _s: PhantomData } }
}
impl Order<Paid> {
    fn ship(self) -> Order<Shipped> { Order { items: self.items, _s: PhantomData } }
}
// Order::<Draft>::new().ship();   // COMPILE ERROR: no method `ship` on Order<Draft>
```

```
 Draft ──pay()──► Paid ──ship()──► Shipped        (each arrow consumes `self`)
   ▲ methods exist only where valid; invalid call = compile error, no runtime cost
```

### 10.3 Observer with closures

```rust
struct EventBus { subs: Vec<Box<dyn Fn(&Event)>> }
impl EventBus {
    fn subscribe(&mut self, f: impl Fn(&Event) + 'static) { self.subs.push(Box::new(f)); }
    fn emit(&self, e: &Event) { for s in &self.subs { s(e); } }
}
```
For cross-thread: `std::sync::mpsc` or `crossbeam`/`tokio::sync::broadcast` channels: *share memory by communicating*.

### 10.4 Composite & Visitor via enum

```rust
enum Expr {
    Num(f64),
    Add(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
}
fn eval(e: &Expr) -> f64 {
    match e {
        Expr::Num(n)    => *n,
        Expr::Add(a, b) => eval(a) + eval(b),
        Expr::Mul(a, b) => eval(a) * eval(b),
        Expr::Neg(a)    => -eval(a),
    }
}
fn pretty(e: &Expr) -> String { /* another "visitor" is just another function */ todo!() }
```
`Box` is needed because a recursive type must have a finite size; `Box<Expr>` is a pointer (8 bytes).

### 10.5 Plugin registry (open set, runtime chosen)

```rust
use std::collections::HashMap;

trait Plugin: Send + Sync { fn name(&self) -> &str; fn run(&self, input: &str) -> String; }

#[derive(Default)]
struct Registry { plugins: HashMap<String, Box<dyn Plugin>> }

impl Registry {
    fn register(&mut self, p: Box<dyn Plugin>) { self.plugins.insert(p.name().to_owned(), p); }
    fn run(&self, name: &str, input: &str) -> Option<String> {
        self.plugins.get(name).map(|p| p.run(input))
    }
}
```

---

## 11. A Real Architecture: Hexagonal / Ports-and-Adapters in Rust

This section shows **how the five tools combine in a realistic application**. Domain: a small *Order Service* with persistence, payments, and notifications.

### 11.1 The big picture

```
                        ┌────────────────────────────────────────────────────────┐
                        │                    DRIVING SIDE (inbound)              │
                        │   HTTP handler (axum)   CLI (clap)   Tests / scripts   │
                        └──────────────────────────────┬─────────────────────────┘
                                                       │ calls
                                                       ▼
 ┌─────────────────────────────────────────────────────────────────────────────────────────┐
 │                                  APPLICATION  (use cases)                                │
 │                    struct OrderService<R, P, N>  (generic over ports)                    │
 │                       place_order(), pay_order(), cancel_order()                         │
 │                                                                                          │
 │   ┌───────────────────────────── DOMAIN (pure Rust, no I/O) ─────────────────────────┐  │
 │   │  struct Order { id, items, status: OrderStatus }     enum OrderStatus {…}         │  │
 │   │  struct Money(i64)    struct OrderId(Uuid)           enum DomainError {…}         │  │
 │   │  impl Order { fn new(..)->Result<..>, fn pay(&mut self), fn total(&self)->Money } │  │
 │   └───────────────────────────────────────────────────────────────────────────────────┘  │
 │                                                                                          │
 │   PORTS (traits owned by the application / domain layer)                                 │
 │   ┌──────────────────────┐ ┌──────────────────────┐ ┌──────────────────────┐             │
 │   │ trait OrderRepo      │ │ trait PaymentGateway │ │ trait Notifier       │             │
 │   │  save / find         │ │  charge(Money)       │ │  send(Notification)  │             │
 │   └──────────▲───────────┘ └──────────▲───────────┘ └──────────▲───────────┘             │
 └──────────────┼────────────────────────┼────────────────────────┼─────────────────────────┘
                │ implements             │ implements             │ implements
 ┌──────────────┴───────────┐ ┌──────────┴───────────┐ ┌──────────┴───────────┐
 │ ADAPTER: PgOrderRepo     │ │ ADAPTER: StripeGw    │ │ ADAPTER: SmtpNotifier │   ← real
 │ ADAPTER: InMemoryRepo    │ │ ADAPTER: FakeGateway │ │ ADAPTER: NoopNotifier │   ← tests
 └──────────────┬───────────┘ └──────────┬───────────┘ └──────────┬────────────┘
                ▼                        ▼                        ▼
           PostgreSQL               Stripe HTTPS API          SMTP server
                        DRIVEN SIDE (outbound infrastructure)

 DEPENDENCY RULE:  adapters ──► application ──► domain       (arrows point INWARD only)
 The domain knows nothing about SQL, HTTP, or SMTP.
```

How this maps to the OOP mapping table:

| Concept in diagram | Rust tool |
|---|---|
| Domain entity `Order` | `struct` + `impl` with private fields (encapsulation) |
| `OrderStatus` | `enum` (illegal states unrepresentable) |
| Ports (`OrderRepo`, ...) | `trait` (interfaces) |
| Adapters | `struct` + `impl Trait for ...` |
| `OrderService<R,P,N>` | generics → static dispatch (or `Arc<dyn ...>` for dynamic wiring) |
| Layers | crates / modules with `pub` / `pub(crate)` controlling what's visible |
| Test doubles | alternative `impl`s of the same trait |

### 11.2 Cargo workspace layout (physical architecture)

```
order-service/                      ← Cargo workspace
├── Cargo.toml                      [workspace] members = ["crates/*", "apps/*"]
├── crates/
│   ├── domain/                     ← pure logic; no dependencies on I/O crates
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs              pub mod order; pub mod money; pub mod error;
│   │       ├── order.rs            struct Order (private fields) + impl
│   │       ├── money.rs            struct Money(i64) newtype
│   │       └── error.rs            enum DomainError
│   ├── application/                ← use cases + PORT traits
│   │   ├── Cargo.toml              depends on: domain
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── ports.rs            trait OrderRepo / PaymentGateway / Notifier
│   │       └── service.rs          struct OrderService<R,P,N>
│   └── adapters/                   ← implementations of ports
│       ├── Cargo.toml              depends on: application, sqlx, reqwest, lettre
│       └── src/
│           ├── postgres.rs         impl OrderRepo for PgOrderRepo
│           ├── stripe.rs           impl PaymentGateway for StripeGateway
│           ├── smtp.rs             impl Notifier for SmtpNotifier
│           └── memory.rs           in-memory fakes (also used in tests)
└── apps/
    └── api/                        ← composition root (wires everything)
        ├── Cargo.toml              depends on: application, adapters, axum
        └── src/main.rs

 Crate dependency graph (Cargo enforces: NO cycles, so the layering can't rot):

          apps/api ─────────────┐
              │                 ▼
              │            adapters ──► (sqlx, reqwest, lettre)
              ▼                 │
         application  ◄─────────┘
              │
              ▼
           domain          (leaf: depends on nothing but std / tiny utility crates)
```

This is where Rust's **module/crate system as the encapsulation unit** shines: a crate boundary is a hard wall; `pub(crate)` keeps internals internal; Cargo forbids dependency cycles.

### 11.3 The code skeleton

**`domain/src/order.rs`**: entity with invariants.

```rust
use crate::{error::DomainError, money::Money};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OrderId(pub u64);

#[derive(Debug, Clone, PartialEq)]
pub enum OrderStatus { Draft, Paid { receipt: String }, Cancelled }

#[derive(Debug, Clone)]
pub struct Order {
    id: OrderId,                 // private: can't be mutated from outside
    lines: Vec<(String, Money)>,
    status: OrderStatus,
}

impl Order {
    pub fn new(id: OrderId, lines: Vec<(String, Money)>) -> Result<Self, DomainError> {
        if lines.is_empty() { return Err(DomainError::EmptyOrder); }
        Ok(Self { id, lines, status: OrderStatus::Draft })
    }
    pub fn id(&self) -> OrderId { self.id }
    pub fn status(&self) -> &OrderStatus { &self.status }
    pub fn total(&self) -> Money { self.lines.iter().map(|(_, m)| *m).sum() }

    pub fn mark_paid(&mut self, receipt: String) -> Result<(), DomainError> {
        match self.status {
            OrderStatus::Draft => { self.status = OrderStatus::Paid { receipt }; Ok(()) }
            _ => Err(DomainError::InvalidTransition),
        }
    }
}
```

**`application/src/ports.rs`**: the interfaces (traits).

```rust
use domain::{order::{Order, OrderId}, money::Money};

pub trait OrderRepo {
    type Error: std::error::Error + Send + Sync + 'static;
    fn save(&self, o: &Order) -> Result<(), Self::Error>;
    fn find(&self, id: OrderId) -> Result<Option<Order>, Self::Error>;
}
pub trait PaymentGateway {
    fn charge(&self, amount: Money) -> Result<String /* receipt */, PaymentError>;
}
pub trait Notifier { fn order_paid(&self, id: OrderId); }
```

**`application/src/service.rs`**: use case orchestrating ports (generic = static dispatch).

```rust
pub struct OrderService<R, P, N> { repo: R, pay: P, notify: N }

impl<R: OrderRepo, P: PaymentGateway, N: Notifier> OrderService<R, P, N> {
    pub fn new(repo: R, pay: P, notify: N) -> Self { Self { repo, pay, notify } }

    pub fn pay_order(&self, id: OrderId) -> Result<(), AppError> {
        let mut order = self.repo.find(id).map_err(AppError::repo)?
                                 .ok_or(AppError::NotFound)?;
        let receipt = self.pay.charge(order.total())?;
        order.mark_paid(receipt)?;                    // domain rule enforced inside entity
        self.repo.save(&order).map_err(AppError::repo)?;
        self.notify.order_paid(id);
        Ok(())
    }
}
```

**`apps/api/src/main.rs`**: *composition root*: the only place that knows all concrete types.

```rust
fn main() {
    let svc = OrderService::new(
        PgOrderRepo::connect(&env("DATABASE_URL")),
        StripeGateway::new(env("STRIPE_KEY")),
        SmtpNotifier::new(env("SMTP_URL")),
    );
    // hand `Arc::new(svc)` to axum handlers...
}

// In tests:
// OrderService::new(InMemoryRepo::default(), FakeGateway::ok(), NoopNotifier)
```

If you want runtime-swappable wiring (feature flags, config-driven choice), make fields `Arc<dyn PaymentGateway>` etc. instead of generics: same architecture, dynamic dispatch.

### 11.4 Request flow through the layers

```
 HTTP POST /orders/42/pay
        │
        ▼
 ┌───────────────┐   1. parse + validate input → OrderId(42)
 │ axum handler  │
 └──────┬────────┘
        │ svc.pay_order(OrderId(42))                         (static call, inlinable)
        ▼
 ┌───────────────────────────┐
 │ OrderService::pay_order   │
 │  2. repo.find(id) ───────────────► PgOrderRepo ──► SELECT …   (trait method, monomorphized)
 │  3. pay.charge(total) ───────────► StripeGateway ─► HTTPS     (trait method)
 │  4. order.mark_paid(receipt) ────► Domain: validates state transition (pure fn)
 │  5. repo.save(&order) ───────────► PgOrderRepo ──► UPDATE …
 │  6. notify.order_paid(id) ───────► SmtpNotifier ─► SMTP
 └──────┬────────────────────┘
        │ Result<(), AppError>
        ▼
 handler maps AppError → HTTP status (404, 402, 409, 500)
```

### 11.5 Layout of a `dyn`-based plugin system (runtime-wired architecture)

```
 ┌──────────────────────────────  Host application  ───────────────────────────────┐
 │                                                                                 │
 │   Registry                                                                      │
 │   ┌─────────────────────────────────────────────────────────────────────────┐   │
 │   │ HashMap<String, Box<dyn Plugin>>                                        │   │
 │   │  "csv"  ─► [data ptr │ vtable ptr] ─┐                                   │   │
 │   │  "json" ─► [data ptr │ vtable ptr] ─┼─┐                                 │   │
 │   │  "xml"  ─► [data ptr │ vtable ptr] ─┼─┼─┐                               │   │
 │   └──────────────────────────────────────┼─┼─┼───────────────────────────────┘   │
 │                                          ▼ ▼ ▼                                   │
 │                          heap: CsvPlugin  JsonPlugin  XmlPlugin   (different     │
 │                                                                    sizes/types)  │
 │   static memory: 3 vtables  ── each has { drop, size, align, name(), run() }     │
 └─────────────────────────────────────────────────────────────────────────────────┘
   lookup(name) → &dyn Plugin → plugin.run(input) → indirect call through vtable
```

### 11.6 The data-oriented alternative: ECS-style composition (games/simulations)

When "objects" have many optional capabilities, OOP inheritance explodes (`FlyingSwimmingEnemy`...). Rust's ownership favors **data-oriented design**:

```
   Entities are just IDs.  Components are plain structs stored in dense arrays.
   Systems are functions that iterate components.

   Entity IDs:      0        1        2        3
                    │        │        │        │
   Position[]  ┌────┴───┬────┴───┬────────┬────┴───┐
               │ (1,2)  │ (5,5)  │   —    │ (0,9)  │
   Velocity[]  ├────────┼────────┼────────┼────────┤
               │ (1,0)  │   —    │   —    │ (0,-1) │
   Health[]    ├────────┼────────┼────────┼────────┤
               │  100   │   40   │   —    │   —    │
               └────────┴────────┴────────┴────────┘

   fn movement_system(pos: &mut [Position], vel: &[Velocity]) { … }   // behavior = function
```
Bevy (a Rust game engine) is built this way: composition over inheritance taken to its logical end.

---

## 12. Decision Flowcharts: What Do I Use When?

### 12.1 "I need to model a thing": `struct`, `enum`, or `trait`?

```
                         What am I modeling?
                                 │
        ┌────────────────────────┼──────────────────────────────┐
        ▼                        ▼                              ▼
  "A thing with           "ONE OF several           "A capability / contract
   several parts"          alternatives"             that different types share"
        │                        │                              │
     struct                    enum                          trait
   (+ impl)             (+ match, + impl)          (+ impl Trait for Type)
        │                        │                              │
  Fields private?          Closed set of              Who is the caller?
  Invariants?              variants?  ✔                       │
  → constructor fn         If open/extensible  ──────► see 12.2
```

### 12.2 "I have a trait: generics, `dyn`, or `enum`?"

```
                  Need to hold DIFFERENT concrete types together,
                  or choose the type at RUNTIME?
                              │
                 ┌────────────┴────────────┐
                 NO                        YES
                 │                         │
        ┌────────┴─────────┐      Is the set of types CLOSED
        │ Use GENERICS     │      (you control all of them)?
        │ fn f<T: Tr>(..)  │               │
        │ or impl Trait    │       ┌───────┴────────┐
        │ (fastest,        │       YES              NO (plugins/open)
        │  monomorphized)  │       │                │
        └──────────────────┘     ENUM           Box<dyn Trait> / Arc<dyn Trait>
                                (no heap,       (vtable; check trait is
                                 exhaustive)     dyn-compatible)
```

### 12.3 "How should my method take `self`?"

```
 Does the method need to ... ?
   │
   ├─ only READ the object ───────────────────────► &self
   ├─ MODIFY the object, keep using it ───────────► &mut self
   ├─ CONSUME the object (convert/finish/transition,
   │   builder step, return an owned part) ───────► self   (mut self for builders)
   └─ keep a shared-owner alive (store a clone) ──► self: &Rc<Self> / Arc<Self>  (rare)
```

### 12.4 "How do I share this data?"

```
 One owner is enough?  ──── yes ──► plain value / Box<T>; lend with &T / &mut T
        │ no
        ▼
 Multiple threads?
   ├─ no  ─► Rc<T>   + need mutation? ─► Rc<RefCell<T>>  (Weak for back-pointers)
   └─ yes ─► Arc<T>  + need mutation? ─► Arc<Mutex<T>> / Arc<RwLock<T>> / atomics / channels
 Graph-like with cycles? ─► consider indices into Vec (arena) instead of pointers
```

### 12.5 "How do I make an invalid state impossible?"

```
 Is the state decided at COMPILE time (known protocol order)?  ─► typestate (generic marker)
 Decided at RUNTIME but only certain combos valid?             ─► enum with data per variant
 A single value with a restricted range/format?                ─► newtype + validating constructor
 A value that must not be used after an action?                ─► method taking `self` (consume)
```

---

## 13. Common Pitfalls for OOP Converts

| # | Pitfall | Why it happens | Do this instead |
|---|---|---|---|
| 1 | Trying to build class hierarchies / `struct B: A` | muscle memory | composition + traits; ask "is this a closed set (enum) or capability (trait)?" |
| 2 | `Rc<RefCell<T>>` everywhere | recreating GC object graphs | tree ownership; pass `&mut`; indices into `Vec`; restructure so one owner mutates |
| 3 | Back-pointers (child → parent) | object-graph mindset | pass parent as parameter, use `Weak`, or use IDs |
| 4 | `Box<dyn Trait>` by default | Java interface habit | start with generics / enum; use `dyn` only for runtime heterogeneity |
| 5 | Getter/setter for every field | JavaBeans habit | `pub` for plain data; meaningful methods for invariants |
| 6 | `.clone()` to silence the borrow checker | frustration | restructure borrows, use references, shorten scopes; clone intentionally |
| 7 | `.unwrap()` everywhere | null/exception habit | `?`, `match`, `unwrap_or*`; `expect("why this can't fail")` only for invariants |
| 8 | Self-referential structs | wanting `this` pointers to fields | store indices/ranges, or use `Pin`/crates like `ouroboros` (advanced) |
| 9 | Fighting `&mut self` splitting ("cannot borrow `*self` as mutable more than once") | methods hold borrow of all `self` | borrow **fields** separately (destructure), split struct into sub-structs, or make helper functions take specific fields |
| 10 | Using `Deref` to emulate inheritance | looks like inheritance | explicit delegation / traits |
| 11 | Big God-trait with many methods | fat interface habit | small, focused traits; compose via bounds (`T: A + B`) |
| 12 | Using `String` for everything | stringly typed APIs | newtypes + enums |
| 13 | Putting lifetimes on every struct | thinking "references = pointers" | prefer owned fields in long-lived types |
| 14 | `dyn Trait` with generic methods / returning `Self` | not dyn compatible | `where Self: Sized`, or restructure |
| 15 | Over-abstracting with traits early | "program to an interface" dogma | write concrete code first; extract a trait when 2+ real implementors or a test seam is needed |
| 16 | Global mutable singletons | static-method habit | pass context/dependencies explicitly |

#### The "cannot borrow as mutable twice" self-problem (illustrated)

```rust
struct Game { players: Vec<Player>, log: Vec<String> }

impl Game {
    fn bad(&mut self) {
        for p in &self.players {          // immutable borrow of self.players
            self.record(p.name.clone());  // ERROR: needs &mut self (whole struct)
        }
    }
    fn good(&mut self) {
        for p in &self.players {          // borrows ONLY the `players` field
            self.log.push(p.name.clone());// borrows ONLY the `log` field → disjoint, OK
        }
    }
    fn record(&mut self, s: String) { self.log.push(s); }
}
```
Lesson: the borrow checker tracks **fields** individually *inside a function body*, but not across method calls that take `&mut self` (a method signature borrows the whole struct). Design helper methods around smaller sub-structs when this bites.

---

## 14. Cheat Sheet

```
 DATA            struct S { a: T }  struct S(T)  struct S;   enum E { A, B(T), C{x:T} }
 BEHAVIOR        impl S { fn new()->Self; fn f(&self); fn g(&mut self); fn h(self) }
 CONTRACT        trait Tr { type A; const C: u32; fn m(&self); fn d(&self){..} }
 IMPLEMENT       impl Tr for S { .. }        impl<T: Bound> Tr for T { .. }   // blanket
 REQUIRE         trait Sub: Super            fn f<T: A + B>(t: T)   where T: A
 STATIC POLY     fn f<T: Tr>(t: &T)          fn f(t: &impl Tr)       fn f() -> impl Tr
 DYNAMIC POLY    &dyn Tr   Box<dyn Tr>   Rc<dyn Tr>   Arc<dyn Tr + Send + Sync>
 CLOSED POLY     enum + match
 PRIVACY         (none)=module  pub(super)  pub(crate)  pub(in path)  pub
 INVARIANTS      private fields + validating `new() -> Result<Self,E>`
 CLEANUP         impl Drop for S
 NULL            Option<T>      ERRORS   Result<T,E> + `?`
 SHARING         Rc / Arc / RefCell / Mutex / Weak
 DEFAULTS        #[derive(Default)]   S { x: 1, ..Default::default() }   Builder
 CONVERT         From/Into  TryFrom/TryInto  AsRef  FromStr  Display
 DERIVE          Debug Clone Copy PartialEq Eq Hash PartialOrd Ord Default
```

| If in OOP you'd write… | In Rust write… |
|---|---|
| `class Foo` | `struct Foo` + `impl Foo` |
| `abstract class` with state | trait (behavior) + struct component (state) |
| `interface Foo` | `trait Foo` |
| `class A extends B` | `struct A { b: B }` + delegation, and/or `trait` + default methods |
| `final class` | struct (not extensible by default); `sealed` trait for closed traits |
| `Object`/`any` | generics, `enum`, or `dyn Any` (rare) |
| `List<Animal>` of mixed | `Vec<Box<dyn Animal>>` (open) or `Vec<AnimalEnum>` (closed) |
| `instanceof X` | `match` on enum, or `as_any().downcast_ref::<X>()` |
| `new Foo()` | `Foo::new()` |
| `this.x` | `self.x` |
| `static void f()` | `fn f()` in `impl` (associated) or free function in module |
| `try { } catch { }` | `match result {}` / `?` / `if let Err(e)` |
| `synchronized` | `Mutex<T>` guard (RAII) |
| `Optional<T>` / `null` | `Option<T>` |
| `@Override` | (implicit; method must match trait signature) |
| `toString()` | `impl Display` |
| `equals/hashCode` | `#[derive(PartialEq, Eq, Hash)]` |

---

## 15. Exercises to Cement the Model

Do these; don't just read them. Each one forces one "tool choice" decision.

1. **Struct + impl + invariants.** Build `Temperature(f64)` that can't be below absolute zero. Constructor returns `Result`. Add `to_fahrenheit(&self)`. Prove from `main` that you can't create an invalid one.
2. **Receiver forms.** Build a `Builder` (consumes `self`), a `Counter` (`&mut self`), and a `Report` (`&self`). Try to use the builder after `build()`; read the compiler error closely.
3. **Enum modeling.** Model a vending machine: `Idle`, `HasMoney(u32)`, `Dispensing(Item)`, `OutOfStock`. Write transitions as functions taking `self`. Then redo it as typestate and compare.
4. **Trait + three dispatch styles.** Define `trait Compress { fn compress(&self, data: &[u8]) -> Vec<u8>; }` with `Gzip`, `Zstd`, `NoOp`. Use it via (a) generics, (b) `Vec<Box<dyn Compress>>`, (c) an enum. Benchmark with `criterion` for a tight loop and notice where the differences do/don't matter.
5. **dyn compatibility.** Add `fn duplicate(&self) -> Self` to your trait and try `Box<dyn Compress>`. Read the error. Fix it with `where Self: Sized`, then with `box_clone`.
6. **Composition replacing inheritance.** Take a 3-level Java/C# hierarchy you know (e.g., `Vehicle → Car → ElectricCar`) and redesign: embedded components + small traits (`Drive`, `Charge`). Count how many `protected` members you no longer need.
7. **Supertraits & blanket impls.** Create `trait Entity: Debug + Send + Sync`, then a blanket `impl<T: Entity> Describe for T`.
8. **Encapsulation boundary.** Make a module `bank` that exposes `Account` with only `deposit`, `withdraw`, `balance`. Show from outside that invariants (`balance >= 0`) cannot be broken. Add a `pub(crate)` method used by a sibling module and confirm outside crates can't call it.
9. **Plugin registry.** Implement the registry in §10.5 with three plugins; add a plugin that holds state behind a `Mutex`; run from multiple threads using `Arc<Registry>`.
10. **Hexagonal mini-app.** Reproduce §11 with an `InMemoryRepo` and a `FakeGateway`, write tests for `pay_order` including the failure paths, then swap in a file-based repo without touching `application` or `domain`.

### How to know you "got it"

You've internalized the model when you can answer, without hesitation:

- *Why does Rust split data (`struct`) from behavior (`impl`) from contract (`trait`)?*  → Each is an independent decision; combining them (classes) forces inheritance to do reuse.
- *When is a `trait` the wrong tool and an `enum` the right one?* → Closed, known set of variants; you want exhaustive `match`.
- *What does a `&dyn Trait` look like in memory?* → Two pointers: data + vtable.
- *Why can't I have `Box<dyn Trait>` for a trait with a generic method?* → Vtable would need infinite entries; use `where Self: Sized`.
- *Why is `pub` per-module not per-class?* → The module is the encapsulation (and `unsafe` soundness) boundary.
- *Why does `fn close(self)` prevent use-after-close?* → Move semantics: the caller no longer owns the value.
- *What replaces `extends`?* → Composition for state, traits for contracts and shared behavior, enums for closed hierarchies, generics for reuse.

---

### Further Reading

- *The Rust Programming Language* ("the Book"): ch. 5 (structs), 6 (enums), 10 (generics/traits/lifetimes), 13, 15 (smart pointers), 17 (OOP features)
- *Rust by Example*; *The Rustonomicon* (unsafe & layout); *Rust API Guidelines* (naming, `as_`/`to_`/`into_`, traits to implement)
- *Rust Design Patterns* (rust-unofficial.github.io/patterns), idioms and anti-patterns (including "Deref polymorphism")
- *Programming Rust* (Blandy, Orendorff, Tindall); *Rust for Rustaceans* (Jon Gjengset)
- Talks: "Rust: A Language for the Next 40 Years"; Jon Gjengset's "Crust of Rust" streams on trait objects, `dyn`, lifetimes

> **Final mental model in one picture**
>
> ```
>     struct/enum  ──  WHAT it is            (data, with sum types for alternatives)
>         impl     ──  WHAT it does          (inherent behavior)
>        trait     ──  WHAT it can promise   (shared capability, contract)
>     module/pub   ──  WHAT you may touch    (encapsulation & safety boundary)
>   generics / dyn ──  HOW it's dispatched   (static, zero-cost  vs  dynamic, flexible)
>   composition    ──  HOW it's reused       (own it, don't inherit it)
>   ownership      ──  WHO is responsible    (one owner, borrowed access, deterministic drop)
> ```

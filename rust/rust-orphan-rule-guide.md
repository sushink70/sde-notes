# The Rust Orphan Rule: A Complete Guide

> Compiler behaviour and error messages in this guide were checked with **rustc 1.97.1**. Newer compilers may word messages differently.

## Contents

1. The idea in one minute
2. Vocabulary
3. Why the rule exists
4. Coherence: the bigger picture
5. The basic rule
6. What counts as "local"
7. The precise rule: type parameters and covering
8. Fundamental types and traits
9. Blanket impls
10. Overlap and negative reasoning
11. SemVer: what the rule protects
12. Special cases: inherent impls, `Drop`, `Copy`, auto traits
13. Workarounds
14. Real-world implementations
15. Designing your own library around the rule
16. Macros, workspaces and duplicate versions
17. Reading the compiler errors
18. Unstable features and limits
19. Common misconceptions
20. The mental model
21. Exercises with answers
22. Cheat sheet

---

## 1. The idea in one minute

```rust
impl SomeTrait for SomeType {}
```

**You may write this only if your crate owns the trait, or owns something meaningful in the types.** If you own neither, the impl is an "orphan" and the compiler rejects it.

```text
                        Is the TRAIT yours?
                       YES                NO
                 +-----------------+-----------------+
  Is the    YES  |     ALLOWED     |     ALLOWED     |
  TYPE           | MyTrait, MyType | Display, MyType |
  yours?         +-----------------+-----------------+
             NO  |     ALLOWED     |    REJECTED     |
                 | MyTrait, Vec<u8>| Display, Vec<u8>|
                 +-----------------+-----------------+
```

This table is the right first picture. Generics make it more subtle, which sections 6 to 8 cover.

---

## 2. Vocabulary

| Term | Meaning |
|---|---|
| **Crate** | The unit of compilation. The orphan rule works per crate, not per module, package or workspace. |
| **Local** | Defined in the crate being compiled right now. |
| **Foreign** | Defined in any other crate, including `std`, `core`, `alloc` and your own sibling crates. |
| **Upstream** | A crate you depend on. |
| **Downstream** | A crate that depends on you. |
| **Coherence** | The guarantee that each (trait, types) combination has at most one impl. |
| **Uncovered type parameter** | A bare `T`, not wrapped inside another type. |
| **Blanket impl** | An impl over a bare type parameter: `impl<T: Bound> Trait for T`. |

Anatomy of an impl:

```text
 impl<T>   From<Meters>   for   Vec<T>
      |    |    |               |
      |    |    |               +-- T0: the Self type
      |    |    +------------------ T1: a trait type argument
      |    +----------------------- the trait
      +---------------------------- impl's generic parameters
```

`Self` is position **T0**. The trait's type arguments are **T1, T2, ...** in order. All of them are "input types", and the rule looks at all of them, not only `Self`. Associated types (such as `type Output`) are outputs and play no part.

---

## 3. Why the rule exists

### 3.1 The conflict problem

Imagine there were no orphan rule.

```text
                  +------------------+      +------------------+
                  |    crate: std    |      |   crate: http    |
                  |  trait Display   |      |  struct Request  |
                  +--------+---------+      +--------+---------+
                           |                         |
              +------------+------------+------------+
              |                         |
   +----------v-----------+   +---------v------------+
   |    crate: logger     |   |    crate: audit      |
   | impl Display         |   | impl Display         |
   |   for Request        |   |   for Request        |
   | "GET /users"         |   | "[AUDIT] user=42"    |
   +----------+-----------+   +---------+------------+
              |                         |
              +------------+------------+
                           |
                 +---------v----------+
                 |   crate: your_app  |
                 | println!("{req}"); |  <-- which impl runs?
                 +--------------------+
```

Both `logger` and `audit` compile fine alone. Your app breaks only when you use both, and you can fix neither.

### 3.2 It is about correctness, not only ambiguity

Suppose two crates could each implement `Hash` for the same foreign key type differently.

```text
 crate A inserts "k"             crate B looks up "k"
 uses Hash impl #1               uses Hash impl #2
        |                               |
        v                               v
   hash = 0x1A..                   hash = 0x9F..
        |                               |
        v                               v
  +-----------+-----------+-----------+-----------+
  | bucket 0  | bucket 1  | bucket 2  | bucket 3  |
  |           |  "k" here |           | looks here|
  +-----------+-----------+-----------+-----------+
                                        => "not found"
```

The same `HashMap` value crosses both crates, so it must see **one** `Hash` impl everywhere. This is often called the "hash table problem".

### 3.3 Stability

Without the rule, a library adding an impl for its own type could break an app that had already written that impl. Every release of every popular crate would be a risk.

**Summary:** the rule buys global consistency and safe upgrades. The price is that you sometimes need a wrapper type.

---

## 4. Coherence: the bigger picture

```text
                       COHERENCE
        "at most one impl for any trait + types"
                           |
             +-------------+--------------+
             |                            |
       OVERLAP CHECK                 ORPHAN CHECK
   "do two impls I can see      "am I the right crate to
    apply to the same type?"     write this impl at all?"
             |                            |
          E0119                     E0117 / E0210
```

The overlap check handles conflicts the compiler can see now. The orphan check handles conflicts between crates that cannot see each other. Each needs the other.

Both happen at compile time. There is no runtime cost, and `dyn Trait` vtables and monomorphised generics can rely on a single impl.

---

## 5. The basic rule

```rust
use std::fmt;

trait Summary {
    fn summary(&self) -> String;
}

struct Invoice {
    total_paise: u64,
}

// Local trait, local type
impl Summary for Invoice {
    fn summary(&self) -> String {
        format!("Invoice of {} paise", self.total_paise)
    }
}

// Local trait, foreign type
impl Summary for Vec<u8> {
    fn summary(&self) -> String {
        format!("{} bytes", self.len())
    }
}

// Foreign trait, local type
impl fmt::Display for Invoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.summary())
    }
}
```

Foreign trait on a foreign type is rejected:

```rust
impl std::fmt::Display for Vec<u8> {
    fn fmt(&self, _: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Ok(())
    }
}
```

```text
error[E0117]: only traits defined in the current crate can be implemented
              for types defined outside of the crate
   = note: impl doesn't have any local type before any uncovered type
           parameters
   = note: define and implement a trait or new type instead
```

---

## 6. What counts as "local"

The outermost type constructor usually decides. In the table, `L` is your local struct.

| Type | Local? | Why |
|---|---|---|
| `struct L`, `enum L`, `union L` | Yes | You defined it. |
| `L<T>` (your generic type) | Yes | The outer constructor is yours. |
| `dyn MyTrait` | Yes | Trait objects of local traits are local. |
| `&L`, `&mut L` | Yes | References are fundamental (section 8). |
| `Box<L>`, `Pin<L>` | Yes | Also fundamental. |
| `Box<dyn MyTrait>` | Yes | Fundamental around a local type. |
| `Vec<L>`, `Option<L>`, `Arc<L>`, `Rc<L>` | **No** | The outer type is foreign. |
| `PhantomData<L>` | **No** | An ordinary foreign generic. |
| `(L,)`, `[L; 1]`, `[L]` | **No** | Built-in tuple, array, slice. |
| `*const L`, `fn(L)` | **No** | Raw pointers and fn pointers are not fundamental. |
| `u8`, `str`, `bool`, `()` | **No** | Primitives are foreign. |
| `type M = Vec<u8>;` | **No** | An alias is only a new name. |
| `use other::Thing;`, `pub use` | **No** | Importing or re-exporting does not move ownership. |

```text
  Box<L>                      Vec<L>
  +------------------+        +------------------+
  | Box  (see-through)|       | Vec  (opaque,    |
  |   +----------+   |        |       foreign)   |
  |   |  L local |   |        |   +----------+   |
  |   +----------+   |        |   |  L local |   |
  +------------------+        |   +----------+   |
     => counts as LOCAL       +------------------+
                                 => counts as FOREIGN
```

Writing a trait impl for a trait object is allowed because the trait object is yours:

```rust
use std::fmt;

trait Plugin {
    fn name(&self) -> &str;
}

impl fmt::Display for dyn Plugin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "plugin:{}", self.name())
    }
}
```

---

## 7. The precise rule: type parameters and covering

### 7.1 The formal statement

For `impl<P1..Pn> Trait<T1..Tn> for T0`, the impl passes the orphan check if **either**:

1. `Trait` is local, **or**
2. both of these hold:
   - at least one of `T0..Tn` is a local type `Ti`, and
   - no **uncovered** type parameter appears in `T0..Ti-1`, where `Ti` is the **first** local type.

### 7.2 Covered and uncovered

```text
   T              uncovered   (bare: could become ANY type)
   Vec<T>         covered     (can only ever be some Vec)
   (T,)           covered
   MyType<T>      covered
   &T             UNCOVERED   (fundamental: see-through)
   &mut T         UNCOVERED
   Box<T>         UNCOVERED
   Pin<T>         UNCOVERED
```

### 7.3 The scanning algorithm

Read the positions left to right, starting with `Self`.

```text
          T0 (Self)  ->  T1  ->  T2  ->  ...
             |
             v
   +-----------------------+
   | Is this a local type? |--- yes ---> ACCEPT
   +-----------+-----------+
               | no
               v
   +-----------------------+
   | Is it a bare T        |--- yes ---> REJECT (E0210)
   | (or &T, Box<T>...)?   |
   +-----------+-----------+
               | no
               v
        move to next position
               |
        none left? -----------------> REJECT (E0117)
```

### 7.4 Walkthroughs

In this table `Tr` and `Tr2<A, B>` are foreign traits (`Tr<X = Self>` has one optional argument), `L` is local, and `T` is generic.

| Impl | Scan | Result |
|---|---|---|
| `impl Tr<L> for i32` | `i32` foreign, `L` local | OK |
| `impl<T> Tr<L> for T` | `T` is bare before any local | E0210 |
| `impl<T> From<L> for Vec<T>` | `Vec<T>` covered, `L` local | OK |
| `impl From<L> for i32` | `i32` foreign, `L` local | OK |
| `impl<T> Tr2<T, L> for i32` | `i32`, then bare `T` | E0210 |
| `impl<T> Tr2<Vec<T>, L> for i32` | `i32`, `Vec<T>`, `L` | OK |
| `impl<T> Tr2<L, T> for i32` | `i32`, `L` found; later `T` is fine | OK |
| `impl<T> Tr for MyGeneric<T>` | local at T0 | OK |
| `impl<T> From<MyGeneric<T>> for T` | bare `T` at T0 | E0210 |

Why does **order** matter? It gives each pair of crates exactly one owner.

```text
   crate A owns type A          crate B depends on A, owns type B

   May A write:  impl<T> Tr<A> for T ?    NO  (bare T comes first)
   May B write:  impl    Tr<A> for B ?    YES (B is local at T0)

   If both were allowed, they would collide on  "Tr<A> for B".
```

---

## 8. Fundamental types and traits

A few items in the standard library are marked `#[fundamental]`, an unstable attribute you cannot use on stable Rust.

**Fundamental types:** `&T`, `&mut T`, `Box<T>`, `Pin<P>`.

They have two effects, and you should remember both:

```text
  EFFECT 1 (helps you):     Wrapper<LocalType>  is treated as local
  EFFECT 2 (restricts you): Wrapper<T>          does NOT cover T
```

For example, a foreign trait on a boxed local type:

```rust
struct Token(String);

impl std::ops::Neg for Box<Token> {
    type Output = Token;
    fn neg(self) -> Token {
        *self
    }
}
```

**Fundamental traits** include `Sized` and the `Fn`, `FnMut`, `FnOnce` family. For these, the upstream promises that adding a new impl for an existing type is a breaking change. So the compiler may rely on "this type does not implement `Fn`":

```rust
trait Handler {}
struct Static;

impl<F: Fn()> Handler for F {}
impl Handler for Static {} // OK: Static is not Fn, and that is dependable
```

---

## 9. Blanket impls

```rust
trait Loggable {
    fn log_line(&self) -> String;
}

impl<T: std::fmt::Debug> Loggable for T {
    fn log_line(&self) -> String {
        format!("[log] {self:?}")
    }
}
```

**Only the crate that owns the trait can write a blanket impl.** For a foreign trait, `T` is uncovered at T0:

```rust
// Suppose Tr comes from another crate
impl<T> Tr for T {}
```

```text
error[E0210]: type parameter `T` must be used as the type parameter for
              some local type (e.g., `MyStruct<T>`)
```

This is also why you cannot write "implement `Display` for everything that implements my trait". The fix is a wrapper:

```rust
use std::fmt;

trait Describe {
    fn describe(&self) -> String;
}

struct Described<T>(T);

impl<T: Describe> fmt::Display for Described<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.describe())
    }
}
```

```text
  impl<T> Display for T              impl<T> Display for Described<T>
                  ^                                    ^^^^^^^^^^^^
                  claims the whole                     claims only a
                  universe: REJECTED                   space you own: OK
```

Blanket impls are powerful and permanent. Once you publish one, downstream crates cannot write more specific impls for types that match it.

---

## 10. Overlap and negative reasoning

### 10.1 Plain overlap

```rust
trait Mine {}
struct L;

impl<T> Mine for T {}
impl Mine for L {} // E0119: L already matches T
```

Rust has no stable "the more specific impl wins".

### 10.2 "Upstream crates may add new impls"

```rust
use std::fmt::Display;

trait Mine {}
impl<T: Display> Mine for T {}
impl Mine for Vec<u8> {}
```

```text
error[E0119]: conflicting implementations of trait `Mine` for type `Vec<u8>`
  = note: upstream crates may add a new impl of trait `std::fmt::Display`
          for type `std::vec::Vec<u8>` in future versions
```

`Vec<u8>` does not implement `Display` today. The compiler still refuses, because `std` is allowed to add it later.

### 10.3 When negative reasoning is allowed

The compiler may assume "type X does not implement trait Y" only when nobody else could add that impl without it being a breaking change, or when only your crate could add it.

```rust
use std::fmt::Display;

trait Mine {}
struct L;

impl<T: Display> Mine for T {}
impl Mine for L {} // OK: only THIS crate could make L implement Display
```

`&L` also works here, because it is fundamental. `Option<T>` next to `impl<T: Display>` does not.

```text
  Who could add  "X: Display"  later?

   X = L          only you              -> compiler may trust "no"
   X = &L         only you (&)          -> compiler may trust "no"
   X = Vec<u8>    std, at any time      -> compiler may NOT assume
```

---

## 11. SemVer: what the rule protects

The design comes mainly from RFC 1023 (rebalancing coherence) and RFC 2451 (re-rebalancing coherence, which permitted impls such as `impl<T> From<L> for Vec<T>`, stable since Rust 1.41).

The deal between crates:

| Change an upstream crate makes | Breaking? |
|---|---|
| Add a new trait | Usually not (method name ambiguity is a minor risk) |
| Add an impl of a trait for a specific type, `impl Tr for Vec<u8>` | Generally considered minor |
| Add a **blanket** impl over a bare `T` or `&T` | **Yes, major** |
| Remove any impl | **Yes, major** |
| Add an impl of a fundamental trait to an existing type | **Yes, major** |

```text
   upstream may grow here           you may write here
  +---------------------------+   +---------------------------+
  | impls involving only      |   | impls that mention YOUR   |
  | upstream's types          |   | local type before any     |
  |                           |   | bare T                    |
  +---------------------------+   +---------------------------+
          these two regions never intersect
```

"Minor" does not mean "never breaks anything". A new impl can make type inference ambiguous in downstream code, for example around `.into()` or `.as_ref()`.

---

## 12. Special cases

### 12.1 Inherent impls (E0116)

The rule for methods without a trait is stricter: the type **must** be local.

```rust
impl String {
    fn shout(&self) -> String { self.to_uppercase() }
}
// error[E0116]: cannot define inherent `impl` for a type outside of the
// crate where the type is defined
```

Being fundamental does not help you add inherent methods to `Box` or `&T`. Use an extension trait (13.2).

### 12.2 `Drop`

`Drop` can be implemented only for local structs, enums and unions. `impl Drop for Box<L>` is rejected with E0120. To run cleanup for a foreign value, wrap it in your own struct.

### 12.3 `Copy`

`Copy` follows the orphan rule, and additionally every field must be `Copy`. You cannot make a foreign type `Copy`.

### 12.4 Auto traits (`Send`, `Sync`, `Unpin`, ...)

The compiler implements these automatically from a type's fields. You cannot manually implement `Send` for a foreign type such as `Vec<L>`. To assert thread safety for a foreign handle, wrap it:

```rust
struct FfiHandle(*mut std::ffi::c_void);

// SAFETY: valid only if the underlying C library really allows this handle
// to be moved between threads. You must check its documentation.
unsafe impl Send for FfiHandle {}
```

---

## 13. Workarounds

```text
  "I want  impl ForeignTrait for ForeignType"
                       |
     +-----------------+------------------+
     | Can I change either crate?         |
     +-----------------+------------------+
          yes |                  | no
              v                  v
     add the impl upstream   What do I need?
     (often behind a         |
      feature flag)          +-- only new methods ----> extension trait
                             +-- the trait bound -----> newtype
                             +-- only formatting -----> adapter wrapper
                             +-- only serde ----------> remote / with
                             +-- trait has a generic -> local marker param
```

### 13.1 The newtype pattern

```rust
struct Recipients(Vec<String>);

impl std::fmt::Display for Recipients {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.join(", "))
    }
}
```

Memory layout:

```text
  Vec<String>               Recipients(Vec<String>)
  +-------+-------+-----+   +-------+-------+-----+
  |  ptr  |  cap  | len |   |  ptr  |  cap  | len |
  +-------+-------+-----+   +-------+-------+-----+
                             identical contents, no extra indirection
                             (order of the three words is unspecified)
```

The wrapper has no runtime cost in practice. Add `#[repr(transparent)]` if you need the identical layout **guaranteed** (for FFI or sound pointer casts).

The real cost is ergonomic: the wrapper does not inherit the inner type's methods or traits.

| Way to get them back | Use when | Watch out for |
|---|---|---|
| `#[derive(Debug, Clone, ...)]` | Standard derivable traits | Inner type must implement them |
| Explicit forwarding methods | You want a controlled API | Boilerplate |
| `impl Deref` | The wrapper really is "a smart view" of the inner value | Exposes the whole inner API; does **not** pass trait bounds |
| `impl AsRef` / `From` | Explicit conversion | Caller must convert |
| `derive_more` crate | Lots of forwarding | Extra dependency |

Important: `Deref` gives you method calls, not trait implementations. A function `fn f<T: MyBound>(x: T)` will not accept the wrapper just because the inner type satisfies `MyBound`.

### 13.2 Extension traits

A local trait on a foreign type is always allowed.

```rust
pub trait StrExt {
    fn mask_email(&self) -> String;
}

impl StrExt for str {
    fn mask_email(&self) -> String {
        match self.split_once('@') {
            Some((user, domain)) => {
                let first: String = user.chars().take(1).collect();
                format!("{first}***@{domain}")
            }
            None => "***".to_string(),
        }
    }
}
```

Callers must `use` the trait. If the upstream type later gains a method with the same name, the inherent method wins silently in method-call syntax, so pick specific names. `itertools::Itertools` and `futures::StreamExt` use this pattern.

### 13.3 Adapter wrappers (borrowing)

Wrap a reference only for the moment you need the trait. The standard library does this with `Path::display()`.

```rust
pub struct Hex<'a>(pub &'a [u8]);

impl std::fmt::Display for Hex<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for byte in self.0 {
            write!(f, "{byte:02x}")?;
        }
        Ok(())
    }
}
// println!("{}", Hex(&digest));
```

### 13.4 Local type as a trait parameter

If the foreign trait has a type parameter, put your type there.

```rust
// in crate `vendor`
pub trait Render<Ctx> {
    fn render(&self, ctx: &Ctx) -> String;
}

// in your crate
struct Indian;

impl vendor::Render<Indian> for u64 { // foreign trait, foreign Self: still OK
    fn render(&self, _: &Indian) -> String { /* ... */ }
}
```

The trait must have been designed with that parameter. You cannot add one afterwards.

### 13.5 Serde remote derive and `with`

Serde cannot implement `Serialize` for a foreign type on your behalf, so it lets you generate the functions on a local "shadow" definition. See section 14.2.

Alternatives: `#[serde(with = "module")]` with hand-written functions, `#[serde(from = "...", into = "...")]` on your own type, or the `serde_with` crate.

### 13.6 Change the upstream

Open a pull request. Many crates accept impls behind an optional feature. As a temporary measure, `[patch.crates-io]` in `Cargo.toml` points the whole dependency graph at your fork.

### 13.7 Comparison

| Technique | Gives a real trait impl? | Needs upstream change? | Main cost |
|---|---|---|---|
| Newtype | Yes, on the wrapper | No | Wrapping and forwarding |
| Extension trait | Your trait only | No | Does not satisfy foreign bounds |
| Adapter | Yes, on the adapter | No | Wrap at each use |
| Local type parameter | Yes | No (if trait is generic) | Only for suitable traits |
| Serde remote | No (functions used by the field) | No | Duplicated field list; awkward inside `Vec<_>` |
| Upstream feature | Yes, on the original type | Yes | Waiting for a release |

---

## 14. Real-world implementations

### 14.1 Application error type

`From` is foreign, but your error type is local, so both directions work.

```rust
use std::{fmt, io, num::ParseIntError};

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
    BadPort(ParseIntError),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "could not read config: {e}"),
            Self::BadPort(e) => write!(f, "invalid port: {e}"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::BadPort(e) => Some(e),
        }
    }
}

// Foreign -> local: T0 is local
impl From<io::Error> for ConfigError {
    fn from(e: io::Error) -> Self { Self::Io(e) }
}

impl From<ParseIntError> for ConfigError {
    fn from(e: ParseIntError) -> Self { Self::BadPort(e) }
}

// Local -> foreign: T0 is foreign, T1 is local, no bare T
impl From<ConfigError> for io::Error {
    fn from(e: ConfigError) -> Self {
        match e {
            ConfigError::Io(inner) => inner,
            other => io::Error::new(io::ErrorKind::InvalidData, other),
        }
    }
}

pub fn parse_port(text: &str) -> Result<u16, ConfigError> {
    Ok(text.trim().parse()?) // `?` uses From<ParseIntError>
}
```

### 14.2 Serializing a third-party type

```toml
[dependencies]
vendor = { path = "../vendor" }   # stands for any third-party crate
serde = { version = "1", features = ["derive"] }
serde_json = "1"
```

```rust
use serde::{Deserialize, Serialize};
use vendor::GeoPoint; // pub struct GeoPoint { pub lat: f64, pub lon: f64 }

#[derive(Serialize, Deserialize)]
#[serde(remote = "GeoPoint")]
struct GeoPointDef {
    lat: f64,
    lon: f64,
}

#[derive(Serialize, Deserialize)]
pub struct Store {
    pub name: String,
    #[serde(with = "GeoPointDef")]
    pub location: GeoPoint,
}

fn main() {
    let store = Store {
        name: "Indiranagar".into(),
        location: GeoPoint { lat: 12.97, lon: 77.64 },
    };
    let json = serde_json::to_string(&store).expect("serialize");
    println!("{json}");
    // {"name":"Indiranagar","location":{"lat":12.97,"lon":77.64}}
}
```

```text
   GeoPoint (foreign)                 GeoPointDef (local shadow)
   +-----------------+   same fields  +--------------------------+
   | lat, lon        | <------------> | serialize(&GeoPoint, ..) |
   | no Serialize    |                | deserialize(..)          |
   +--------+--------+                +-------------+------------+
            |                                       |
            +---------- Store.location -------------+
                  field type        `with =` functions
```

### 14.3 Indian digit grouping with a local marker

```rust
use vendor::Render; // pub trait Render<Ctx> { fn render(&self, ctx: &Ctx) -> String; }

pub struct Indian;

impl Render<Indian> for u64 {
    fn render(&self, _: &Indian) -> String {
        let s = self.to_string();
        if s.len() <= 3 {
            return s;
        }
        let (head, tail) = s.split_at(s.len() - 3);
        let mut out = String::new();
        for (i, c) in head.chars().enumerate() {
            if i > 0 && (head.len() - i) % 2 == 0 {
                out.push(',');
            }
            out.push(c);
        }
        format!("{out},{tail}")
    }
}

// 12_345_678_u64.render(&Indian)  ==>  "1,23,45,678"
```

### 14.4 Operators with foreign types on the left

```rust
use std::ops::{Add, Mul};

#[derive(Clone, Copy)]
struct Meters(f64);

impl Mul<Meters> for f64 {          // 2.0 * Meters(3.0)
    type Output = Meters;
    fn mul(self, rhs: Meters) -> Meters { Meters(self * rhs.0) }
}

impl Add<Meters> for Meters {
    type Output = Meters;
    fn add(self, rhs: Meters) -> Meters { Meters(self.0 + rhs.0) }
}

impl From<Meters> for f64 {
    fn from(m: Meters) -> f64 { m.0 }
}
```

---

## 15. Designing your own library

Your users live under the orphan rule too. What you leave out, they **cannot** add.

**Implement the common traits eagerly** on public types: `Debug`, `Clone`, `PartialEq`, `Eq`, `Hash`, `Default`, `Display`, `Error` wherever they make sense.

**Offer optional impls for popular crates** behind features:

```toml
[dependencies]
serde = { version = "1", features = ["derive"], optional = true }
```

```rust
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Sku(pub String);
```

**Forward your traits through references and boxes.** Users cannot do this for you, and it must be decided early because adding it later is breaking.

```rust
pub trait Log {
    fn log(&self, line: &str);
}

impl<T: Log + ?Sized> Log for &T {
    fn log(&self, line: &str) { (**self).log(line) }
}

impl<T: Log + ?Sized> Log for Box<T> {
    fn log(&self, line: &str) { (**self).log(line) }
}
```

**Seal a trait** if only you should implement it. This lets you add methods later without breaking anyone.

```rust
mod sealed {
    pub trait Sealed {}
}

pub trait Codec: sealed::Sealed {
    fn name(&self) -> &'static str;
}

pub struct Json;
impl sealed::Sealed for Json {}
impl Codec for Json {
    fn name(&self) -> &'static str { "json" }
}
```

**Think about crate layout.** If `trait` is in crate `a` and `type` is in crate `b`, only `a` or `b` can connect them, and only if one depends on the other.

```text
   app-types            app-db
   struct User          trait Record
        ^                  |
        |                  |
        +---- depends -----+       impl Record for User  lives in app-db

   app-server depends on both and CANNOT write that impl.
```

---

## 16. Macros, workspaces and duplicate versions

### Macros and derives

The check applies to the code **after expansion**, in the crate where it expands. A macro cannot bypass the rule. A macro can save boilerplate for legal impls:

```rust
trait Id {}
macro_rules! impl_id {
    ($($t:ty),*) => { $( impl Id for $t {} )* };
}
impl_id!(u32, u64, String);
```

### Workspaces

Sibling crates in one workspace are still foreign to each other. Splitting a large crate can suddenly produce orphan errors.

### Two versions of one crate

```text
              your_app
             /        \
      foo v1.0        some_lib
      trait Tr            |
                       foo v2.0
                       trait Tr    <-- a DIFFERENT trait

   "the trait `Tr` is not implemented for X"  even though you can see the impl
```

This is not an orphan rule error, but it is often confused with one. Run `cargo tree -d` to find duplicates.

---

## 17. Reading the compiler errors

| Code | Meaning | Usual fix |
|---|---|---|
| E0117 | Foreign trait, no local type where needed | Newtype or local trait |
| E0210 | A bare type parameter comes before any local type | Cover it with a local wrapper |
| E0116 | Inherent impl on a foreign type | Extension trait |
| E0119 | Two impls overlap, or might in future | Narrow a bound, remove one, or use a wrapper |
| E0120 | `Drop` on something that is not a local struct, enum or union | Wrap it |
| E0204 | `Copy` on a type with non-`Copy` parts | Use `Clone` |
| E0658 | You used an unstable feature | Use a stable pattern |

Run `rustc --explain E0210` for the official long explanation.

A debugging routine:

```text
 1. Write the impl as   Trait<T1, ..> for T0
 2. Mark the trait      local / foreign      -> local? then it is E0119 territory
 3. Mark T0, T1, ...    local / foreign / bare parameter
 4. Look through & , &mut, Box, Pin
 5. Scan left to right: local first, or bare T first?
```

---

## 18. Unstable features and limits

| Feature | What it would add | Status on the compiler used here |
|---|---|---|
| Negative impls, `impl !Trait for Type` | A promise that an impl will never exist | Unstable (E0658) |
| `specialization`, `min_specialization` | A more specific impl may override a general one | Unstable, nightly only |
| `#[fundamental]` | Mark your own types or traits as fundamental | Unstable |

**None of these removes the orphan rule.** Specialization is about overlap, not ownership.

Known limits people run into: you cannot write "glue" crates that connect two third-party libraries; popular traits pressure every library to add optional dependencies; and newtypes add friction. Relaxations get proposed regularly, but each has to answer the same question: what happens when two crates disagree?

Compare other languages: Haskell allows orphan instances with a warning, so conflicts can surface late; Swift allows retroactive conformance and warns about the risk. Rust chooses to forbid it.

---

## 19. Common misconceptions

| Myth | Reality |
|---|---|
| "One of the two must be mine, that is all." | With generics, position and covering also matter. |
| "`Vec<MyType>` is mine." | No. `Vec` is not fundamental. `Box<MyType>` is treated as local. |
| "A type alias makes it local." | An alias creates no new type. |
| "`pub use` gives me ownership." | Ownership stays with the defining crate. |
| "Same workspace means same crate." | Each crate is separate. |
| "Only `Self` matters." | Trait type arguments count too. |
| "It does not implement the trait today, so I can rely on that." | Upstream may add it later. |
| "Newtypes are slow." | They compile away in ordinary use. |
| "`Deref` makes the newtype implement the inner traits." | It only affects method lookup and coercion. |

---

## 20. The mental model

Think of **land ownership**.

```text
   The "map" of all possible impls:

                 std's types     serde's types     YOUR types
               +--------------+----------------+----------------+
 std traits    |   std's land |  serde's land  |   your land    |
               +--------------+----------------+----------------+
 serde traits  | serde's land |  serde's land  |   your land    |
               +--------------+----------------+----------------+
 YOUR traits   |   your land  |   your land    |   your land    |
               +--------------+----------------+----------------+

   You build only on your land, so two neighbours can never
   build on the same spot.
```

Cells with two foreign names belong to whichever of the two owns that combination (for example, `serde` implements `Serialize` for `std` types because it owns the trait and depends on `std`).

Three questions, in order:

1. **Who could write this impl?** If a crate other than yours and the two owners could, it must be forbidden.
2. **Could someone else write the same one?** A bare `T` claims types you have never seen.
3. **Could upstream's next release collide with it?** If so, the compiler refuses now.

And one sentence to keep: **every possible impl must have an unambiguous owner.**

---

## 21. Exercises with answers

`Foreign` is a trait from another crate. `L` is your struct. Decide before reading the answers.

1. `impl Foreign for Box<L>`
2. `impl Foreign for std::sync::Arc<L>`
3. `impl<T> Foreign for Vec<T>`
4. `impl std::ops::Add<L> for f64`
5. `impl<T> From<L> for Vec<T>`
6. `impl<T> From<L> for T`
7. `impl std::iter::FromIterator<L> for Vec<u8>`
8. `impl PartialEq<L> for String`
9. `impl Foreign for (L,)`
10. `impl<T: Into<i32>> TryFrom<T> for L`

**Answers**

1. Allowed. `Box` is fundamental.
2. Rejected, E0117. `Arc` is not fundamental.
3. Rejected. No local type anywhere.
4. Allowed. `L` is local at T1.
5. Allowed. `Vec<T>` covers `T`.
6. Rejected, E0210. `T` is bare at T0.
7. Allowed. Same reasoning as 4.
8. Allowed. Same reasoning as 4.
9. Rejected, E0117. Tuples are never local.
10. Passes the orphan check, but fails with E0119: `core` already has a blanket `TryFrom<U> for T where U: Into<T>`, and your impl can overlap it.

---

## 22. Cheat sheet

```text
 +---------------------------------------------------------------+
 |                     ORPHAN RULE                               |
 |                                                               |
 |  impl<..> Trait<T1..Tn> for T0   is allowed if:               |
 |    (a) Trait is local, OR                                     |
 |    (b) some Ti is local AND no bare T appears before it       |
 |                                                               |
 |  SEE-THROUGH:  &   &mut   Box   Pin                           |
 |  OPAQUE:       Vec Option Arc Rc tuples arrays pointers       |
 |                                                               |
 |  ALWAYS OK:    your trait on anything (watch for overlap)      |
 |  NEVER:        inherent impl on a foreign type                |
 |                                                               |
 |  FIXES:        newtype | extension trait | adapter |          |
 |                local type parameter | serde remote | upstream |
 +---------------------------------------------------------------+
```

**Further reading:** the Rust Reference section "Implementations" (orphan rules), RFC 1023, RFC 2451, and `rustc --explain E0117`, `E0210`, `E0119`.
